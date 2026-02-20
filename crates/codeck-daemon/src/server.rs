use crate::pty_manager::PtyManager;
use crate::state::{AppState, ClientHandle, ExecutionState};
use anyhow::Result;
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
        let (stream, peer_addr) = listener.accept().await?;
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
}

/// Handle a single WebSocket client connection
async fn handle_client(
    ws_stream: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    state: Arc<AppState>,
) -> Result<()> {
    let client_id = Uuid::new_v4();
    let (mut ws_sink, mut ws_stream) = ws_stream.split();

    // Create channel for sending messages to this client
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();

    // Register client
    {
        let mut clients = state.connected_clients.write().await;
        clients.insert(
            client_id,
            ClientHandle {
                id: client_id,
                tx: tx.clone(),
            },
        );
    }
    tracing::info!(client_id = %client_id, "client registered");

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
    while let Some(msg) = ws_stream.next().await {
        match msg {
            Ok(Message::Text(text)) => {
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
            Ok(Message::Close(_)) => {
                tracing::info!(client_id = %client_id, "client disconnected");
                break;
            }
            Ok(Message::Ping(data)) => {
                // tokio-tungstenite auto-responds to pings, but log it
                tracing::debug!(client_id = %client_id, "ping received, len={}", data.len());
            }
            Err(e) => {
                tracing::error!(client_id = %client_id, "websocket error: {e}");
                break;
            }
            _ => {} // Ignore binary, pong, etc.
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

        ClientMessage::Authenticate { token: _ } => {
            // MVP: accept all connections
            let _ = tx.send(ServerMessage::AuthResult {
                success: true,
                message: "Authenticated (MVP: no auth)".to_string(),
            });
        }

        ClientMessage::PairRequest {
            code: _,
            device_name,
        } => {
            // MVP: accept all pairing requests
            tracing::info!("pairing request from device: {device_name}");
            let _ = tx.send(ServerMessage::PairResult {
                success: true,
                token: Some("mvp-dummy-token".to_string()),
                message: format!("Paired with {device_name}"),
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
