use crate::pty_manager::PtyManager;
use crate::state::{AppState, ClientHandle, ExecutionState};
use anyhow::{bail, Result};
use codeck_core::crypto;
use codeck_core::protocol::{ClientMessage, ProjectInfo, ServerMessage};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

/// Start the WebSocket server and accept connections
pub async fn start_server(state: Arc<AppState>) -> Result<()> {
    let addr = format!("{}:{}", state.config.host, state.config.port);
    let listener = TcpListener::bind(&addr).await?;
    tracing::info!("WebSocket server listening on ws://{addr}");

    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, peer_addr) = result?;
                tracing::info!("new connection from {peer_addr}");

                let state = state.clone();
                tokio::spawn(async move {
                    match tokio_tungstenite::accept_async(stream).await {
                        Ok(ws_stream) => {
                            if let Err(e) = handle_client(ws_stream, state).await {
                                tracing::error!("client error: {e}");
                            }
                        }
                        Err(e) => {
                            tracing::error!("websocket handshake failed: {e}");
                        }
                    }
                });
            }
            _ = state.shutdown.cancelled() => {
                tracing::info!("server shutting down, stopping accept loop");
                break;
            }
        }
    }

    Ok(())
}

// ── Auth phase ──────────────────────────────────────────────────

type WsSink = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    Message,
>;
type WsStream = futures_util::stream::SplitStream<
    tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
>;

/// Send a ServerMessage directly to a ws_sink (used during auth phase
/// before the channel-based writer task is created).
async fn send_direct(sink: &mut WsSink, msg: &ServerMessage) -> Result<()> {
    let json = serde_json::to_string(msg)?;
    sink.send(Message::Text(json.into())).await?;
    Ok(())
}

/// Two-phase auth: wait for PairRequest or Authenticate as the first
/// message. Returns (client_uuid, device_id) on success.
async fn auth_phase(
    ws_stream: &mut WsStream,
    ws_sink: &mut WsSink,
    state: &Arc<AppState>,
) -> Result<(Uuid, String)> {
    // 30-second timeout for the auth phase
    let auth_result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while let Some(msg) = ws_stream.next().await {
            match msg {
                Ok(Message::Text(text)) => {
                    let text_str: &str = &text;
                    match serde_json::from_str::<ClientMessage>(text_str) {
                        Ok(ClientMessage::PairRequest { code, device_name }) => {
                            return handle_pair_request(&code, &device_name, ws_sink, state).await;
                        }
                        Ok(ClientMessage::Authenticate { token }) => {
                            return handle_authenticate(&token, ws_sink, state).await;
                        }
                        Ok(_) => {
                            let _ = send_direct(
                                ws_sink,
                                &ServerMessage::Error {
                                    code: "AUTH_REQUIRED".into(),
                                    message: "Must authenticate or pair before sending messages"
                                        .into(),
                                },
                            )
                            .await;
                            bail!("client sent non-auth message before authenticating");
                        }
                        Err(e) => {
                            let _ = send_direct(
                                ws_sink,
                                &ServerMessage::Error {
                                    code: "INVALID_MESSAGE".into(),
                                    message: format!("Failed to parse message: {e}"),
                                },
                            )
                            .await;
                            bail!("invalid message during auth: {e}");
                        }
                    }
                }
                Ok(Message::Close(_)) => bail!("client disconnected during auth"),
                Ok(Message::Ping(_)) => {} // auto-handled by tungstenite
                Err(e) => bail!("websocket error during auth: {e}"),
                _ => {} // ignore binary, pong
            }
        }
        bail!("connection closed before auth completed")
    })
    .await;

    match auth_result {
        Ok(result) => result,
        Err(_) => {
            let _ = send_direct(
                ws_sink,
                &ServerMessage::Error {
                    code: "AUTH_TIMEOUT".into(),
                    message: "Authentication timeout (30s)".into(),
                },
            )
            .await;
            bail!("auth phase timed out");
        }
    }
}

async fn handle_pair_request(
    code: &str,
    device_name: &str,
    ws_sink: &mut WsSink,
    state: &Arc<AppState>,
) -> Result<(Uuid, String)> {
    let totp_secret = match &state.config.totp_secret {
        Some(s) => s.clone(),
        None => {
            let _ = send_direct(
                ws_sink,
                &ServerMessage::PairResult {
                    success: false,
                    token: None,
                    message: "Pairing not configured on daemon".into(),
                },
            )
            .await;
            bail!("TOTP secret not configured");
        }
    };

    if !crypto::verify_totp_code(&totp_secret, code) {
        let _ = send_direct(
            ws_sink,
            &ServerMessage::PairResult {
                success: false,
                token: None,
                message: "Invalid pairing code".into(),
            },
        )
        .await;
        bail!("invalid TOTP code");
    }

    // Generate device identity
    let device_id = Uuid::new_v4().to_string();
    let jwt_secret = crypto::generate_jwt_secret();
    let token = crypto::create_jwt(&device_id, device_name, &jwt_secret)?;

    // Persist paired device
    if let Err(e) =
        state
            .storage
            .save_paired_device(&device_id, device_name, &[], &jwt_secret)
    {
        tracing::error!("failed to save paired device: {e}");
        let _ = send_direct(
            ws_sink,
            &ServerMessage::PairResult {
                success: false,
                token: None,
                message: "Internal error saving device".into(),
            },
        )
        .await;
        bail!("storage error: {e}");
    }

    tracing::info!(device_id, device_name, "device paired successfully");

    let _ = send_direct(
        ws_sink,
        &ServerMessage::PairResult {
            success: true,
            token: Some(token),
            message: format!("Paired with {device_name}"),
        },
    )
    .await;

    Ok((Uuid::new_v4(), device_id))
}

async fn handle_authenticate(
    token: &str,
    ws_sink: &mut WsSink,
    state: &Arc<AppState>,
) -> Result<(Uuid, String)> {
    // Peek at the device_id without verifying signature
    let device_id = match crypto::peek_jwt_device_id(token) {
        Ok(id) => id,
        Err(e) => {
            let _ = send_direct(
                ws_sink,
                &ServerMessage::AuthResult {
                    success: false,
                    message: "Invalid token format".into(),
                },
            )
            .await;
            bail!("failed to peek JWT device_id: {e}");
        }
    };

    // Look up device in DB
    let device = match state.storage.get_paired_device(&device_id) {
        Ok(Some(d)) => d,
        Ok(None) => {
            let _ = send_direct(
                ws_sink,
                &ServerMessage::AuthResult {
                    success: false,
                    message: "Unknown device — please pair again".into(),
                },
            )
            .await;
            bail!("device {device_id} not found in database");
        }
        Err(e) => {
            let _ = send_direct(
                ws_sink,
                &ServerMessage::AuthResult {
                    success: false,
                    message: "Internal error".into(),
                },
            )
            .await;
            bail!("storage error looking up device: {e}");
        }
    };

    // Verify the JWT with the per-device secret
    if let Err(e) = crypto::verify_jwt(token, &device.jwt_secret) {
        let _ = send_direct(
            ws_sink,
            &ServerMessage::AuthResult {
                success: false,
                message: "Invalid or expired token — please pair again".into(),
            },
        )
        .await;
        bail!("JWT verification failed for device {device_id}: {e}");
    }

    // Update last seen
    let _ = state.storage.update_device_last_seen(&device_id);

    tracing::info!(
        device_id,
        device_name = device.device_name,
        "device authenticated"
    );

    let _ = send_direct(
        ws_sink,
        &ServerMessage::AuthResult {
            success: true,
            message: "Authenticated".into(),
        },
    )
    .await;

    Ok((Uuid::new_v4(), device_id))
}

// ── Client handler (post-auth) ─────────────────────────────────

/// Handle a single WebSocket client connection
async fn handle_client(
    ws_stream: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    state: Arc<AppState>,
) -> Result<()> {
    let (mut ws_sink, mut ws_stream) = ws_stream.split();

    // ── Auth gate ───────────────────────────────────────────────
    let (client_id, device_id) = match auth_phase(&mut ws_stream, &mut ws_sink, &state).await {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!("auth failed: {e}");
            let _ = ws_sink.close().await;
            return Ok(());
        }
    };

    // ── Post-auth: set up channel + writer task ─────────────────
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();

    {
        let mut clients = state.connected_clients.write().await;
        clients.insert(
            client_id,
            ClientHandle {
                id: client_id,
                tx: tx.clone(),
                device_id: Some(device_id.clone()),
            },
        );
    }
    tracing::info!(client_id = %client_id, device_id, "client registered");

    // Send initial status update
    let status = state.status().await;
    let _ = tx.send(ServerMessage::StatusUpdate(status));

    let pty_manager = Arc::new(PtyManager::new(state.clone()));

    // Writer task: send messages from channel to WebSocket
    let writer_handle = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            match serde_json::to_string(&msg) {
                Ok(json) => {
                    if ws_sink.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    tracing::error!("failed to serialize message: {e}");
                }
            }
        }
    });

    // Reader loop: receive messages from WebSocket and dispatch
    loop {
        tokio::select! {
            msg = ws_stream.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        let text_str: &str = &text;
                        match serde_json::from_str::<ClientMessage>(text_str) {
                            Ok(client_msg) => {
                                tracing::debug!(client_id = %client_id, "received: {:?}", client_msg);
                                handle_message(
                                    client_msg,
                                    client_id,
                                    &tx,
                                    &state,
                                    &pty_manager,
                                )
                                .await;
                            }
                            Err(e) => {
                                tracing::warn!("invalid message from {client_id}: {e}");
                                let _ = tx.send(ServerMessage::Error {
                                    code: "INVALID_MESSAGE".to_string(),
                                    message: format!("Failed to parse message: {e}"),
                                });
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) => {
                        tracing::info!(client_id = %client_id, "client disconnected");
                        break;
                    }
                    Some(Ok(Message::Ping(data))) => {
                        tracing::debug!(client_id = %client_id, "ping received, len={}", data.len());
                    }
                    Some(Err(e)) => {
                        tracing::error!(client_id = %client_id, "websocket error: {e}");
                        break;
                    }
                    None => break, // stream ended
                    _ => {} // Ignore binary, pong, etc.
                }
            }
            _ = state.shutdown.cancelled() => {
                tracing::info!(client_id = %client_id, "shutdown signal, dropping client");
                break;
            }
        }
    }

    // Unregister client
    {
        let mut clients = state.connected_clients.write().await;
        clients.remove(&client_id);
    }
    tracing::info!(client_id = %client_id, "client unregistered");

    writer_handle.abort();
    Ok(())
}

/// Dispatch a client message to the appropriate handler
async fn handle_message(
    msg: ClientMessage,
    _client_id: Uuid,
    tx: &mpsc::UnboundedSender<ServerMessage>,
    state: &Arc<AppState>,
    pty_manager: &Arc<PtyManager>,
) {
    match msg {
        ClientMessage::Ping { timestamp } => {
            let _ = tx.send(ServerMessage::Pong {
                timestamp,
                server_time: chrono::Utc::now().timestamp_millis(),
            });
        }

        ClientMessage::Authenticate { .. } | ClientMessage::PairRequest { .. } => {
            let _ = tx.send(ServerMessage::Error {
                code: "ALREADY_AUTHENTICATED".into(),
                message: "Already authenticated".into(),
            });
        }

        ClientMessage::SendPrompt(request) => {
            // Check if already running
            {
                let execution = state.active_execution.read().await;
                if execution.is_some() {
                    let _ = tx.send(ServerMessage::Error {
                        code: "BUSY".to_string(),
                        message: "Another execution is already running".to_string(),
                    });
                    return;
                }
            }

            let session_id = request.id;
            let prompt = request.prompt.clone();

            // Create cancellation channel
            let (cancel_tx, cancel_rx) = oneshot::channel();

            // Store execution state
            {
                let mut execution = state.active_execution.write().await;
                *execution = Some(ExecutionState {
                    session_id,
                    prompt: prompt.clone(),
                    cancel_tx,
                });
            }

            // Spawn execution in background
            let pty = pty_manager.clone();
            let state_clone = state.clone();
            tokio::spawn(async move {
                match pty.execute_prompt(request, cancel_rx).await {
                    Ok(_summary) => {
                        tracing::info!(session_id = %session_id, "execution completed");
                    }
                    Err(e) => {
                        tracing::error!(session_id = %session_id, "execution failed: {e}");
                        state_clone
                            .broadcast(&ServerMessage::Error {
                                code: "EXECUTION_ERROR".to_string(),
                                message: format!("Execution failed: {e}"),
                            })
                            .await;
                    }
                }

                // Clear execution state
                let mut execution = state_clone.active_execution.write().await;
                *execution = None;
            });
        }

        ClientMessage::PermissionResponse(response) => {
            let mut pending = state.pending_permissions.write().await;
            if let Some(perm) = pending.remove(&response.request_id) {
                let _ = perm.tx.send(response.approved);
                tracing::info!(
                    request_id = %response.request_id,
                    approved = response.approved,
                    "permission response forwarded"
                );
            } else {
                tracing::warn!(
                    request_id = %response.request_id,
                    "no pending permission found for response"
                );
            }
        }

        ClientMessage::CancelExecution => {
            let mut execution = state.active_execution.write().await;
            if let Some(exec) = execution.take() {
                let _ = exec.cancel_tx.send(());
                tracing::info!(session_id = %exec.session_id, "execution cancel requested");
            } else {
                let _ = tx.send(ServerMessage::Error {
                    code: "NOT_RUNNING".to_string(),
                    message: "No execution is currently running".to_string(),
                });
            }
        }

        ClientMessage::ListProjects => {
            // Merge DB projects with config project_paths
            let mut projects = state
                .storage
                .get_projects()
                .unwrap_or_default();

            // Ensure all config paths are present
            let known_paths: std::collections::HashSet<String> =
                projects.iter().map(|p| p.path.clone()).collect();
            for path in &state.config.project_paths {
                if !known_paths.contains(path) {
                    let name = std::path::Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone());
                    projects.push(ProjectInfo {
                        path: path.clone(),
                        name,
                        last_used: None,
                        git_branch: None,
                    });
                }
            }

            let _ = tx.send(ServerMessage::ProjectList { projects });
        }

        ClientMessage::SwitchProject { path } => {
            let mut active = state.active_project.write().await;
            *active = Some(path.clone());
            tracing::info!("switched active project to: {path}");

            if let Err(e) = state.storage.update_project_last_used(&path) {
                tracing::warn!("failed to update project last_used: {e}");
            }

            let status = state.status().await;
            let _ = tx.send(ServerMessage::StatusUpdate(status));
        }

        ClientMessage::GetHistory { limit } => {
            let active_project = state.active_project.read().await;
            let sessions = state
                .storage
                .get_sessions(active_project.as_deref(), limit)
                .unwrap_or_default();
            let _ = tx.send(ServerMessage::History { sessions });
        }
    }
}
