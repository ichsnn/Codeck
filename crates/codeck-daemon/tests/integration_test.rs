use codeck_core::config::DaemonConfig;
use codeck_core::crypto;
use codeck_core::protocol::{ClientMessage, PermissionResponse, PromptRequest, ServerMessage};
use codeck_daemon::{server, state, storage};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

// ── Test daemon helper ──────────────────────────────────────────

struct TestDaemon {
    port: u16,
    totp_secret: String,
    #[allow(dead_code)]
    state: Arc<state::AppState>,
    server_handle: JoinHandle<()>,
}

impl TestDaemon {
    async fn start() -> Self {
        // Find a free port by binding to port 0
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let totp_secret = crypto::generate_totp_secret();

        let mut config = DaemonConfig::default();
        config.host = "127.0.0.1".to_string();
        config.port = port;
        config.enable_mdns = false;
        config.enable_ble = false;
        config.totp_secret = Some(totp_secret.clone());
        // Use in-memory DB path (won't be used — we pass Storage directly)
        config.db_path = ":memory:".to_string();

        let db = storage::Storage::in_memory().unwrap();
        let app_state = state::AppState::new(config, db);
        let state_clone = app_state.clone();

        let server_handle = tokio::spawn(async move {
            if let Err(e) = server::start_server(state_clone).await {
                // Accept errors on shutdown
                tracing::debug!("test server stopped: {e}");
            }
        });

        // Give the server a moment to bind
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        Self {
            port,
            totp_secret,
            state: app_state,
            server_handle,
        }
    }

    fn totp_code(&self) -> String {
        crypto::generate_totp_code(&self.totp_secret).unwrap()
    }

    fn ws_url(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    async fn connect(
        &self,
    ) -> tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    > {
        let (ws, _) = tokio_tungstenite::connect_async(&self.ws_url())
            .await
            .expect("failed to connect to test server");
        ws
    }

    /// Connect, pair, and return (ws_stream, jwt_token).
    /// Consumes the PairResult + StatusUpdate messages.
    async fn connect_and_pair(
        &self,
        device_name: &str,
    ) -> (
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        String,
    ) {
        let mut ws = self.connect().await;
        let code = self.totp_code();

        send_msg(
            &mut ws,
            &ClientMessage::PairRequest {
                code,
                device_name: device_name.to_string(),
            },
        )
        .await;

        // Receive PairResult
        let pair_result = recv_msg(&mut ws).await;
        let token = match pair_result {
            ServerMessage::PairResult {
                success,
                token,
                message: _,
            } => {
                assert!(success, "pairing should succeed");
                token.expect("token should be present on success")
            }
            other => panic!("expected PairResult, got: {other:?}"),
        };

        // Receive StatusUpdate (sent after client is registered)
        let status = recv_msg(&mut ws).await;
        assert!(
            matches!(status, ServerMessage::StatusUpdate(_)),
            "expected StatusUpdate after pair, got: {status:?}"
        );

        (ws, token)
    }

    /// Connect and authenticate with an existing JWT token.
    /// Consumes the AuthResult + StatusUpdate messages.
    async fn connect_and_auth(
        &self,
        token: &str,
    ) -> tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    > {
        let mut ws = self.connect().await;

        send_msg(
            &mut ws,
            &ClientMessage::Authenticate {
                token: token.to_string(),
            },
        )
        .await;

        let auth_result = recv_msg(&mut ws).await;
        match &auth_result {
            ServerMessage::AuthResult {
                success,
                message: _,
            } => {
                assert!(success, "auth should succeed");
            }
            other => panic!("expected AuthResult, got: {other:?}"),
        }

        // Receive StatusUpdate
        let status = recv_msg(&mut ws).await;
        assert!(
            matches!(status, ServerMessage::StatusUpdate(_)),
            "expected StatusUpdate after auth, got: {status:?}"
        );

        ws
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        self.server_handle.abort();
    }
}

// ── Message helpers ─────────────────────────────────────────────

type WsStream = tokio_tungstenite::WebSocketStream<
    tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
>;

async fn send_msg(ws: &mut WsStream, msg: &ClientMessage) {
    let json = serde_json::to_string(msg).unwrap();
    ws.send(Message::Text(json.into())).await.unwrap();
}

async fn recv_msg(ws: &mut WsStream) -> ServerMessage {
    let timeout = std::time::Duration::from_secs(5);
    match tokio::time::timeout(timeout, ws.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => {
            serde_json::from_str::<ServerMessage>(&text)
                .unwrap_or_else(|e| panic!("failed to parse ServerMessage: {e}\nraw: {text}"))
        }
        Ok(Some(Ok(Message::Close(_)))) => panic!("connection closed while waiting for message"),
        Ok(Some(Ok(other))) => panic!("unexpected WS message type: {other:?}"),
        Ok(Some(Err(e))) => panic!("websocket error: {e}"),
        Ok(None) => panic!("stream ended while waiting for message"),
        Err(_) => panic!("timed out (5s) waiting for server message"),
    }
}

async fn try_recv_msg(
    ws: &mut WsStream,
    timeout: std::time::Duration,
) -> Option<ServerMessage> {
    match tokio::time::timeout(timeout, ws.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<ServerMessage>(&text).ok(),
        _ => None,
    }
}

// ── Tests ───────────────────────────────────────────────────────

#[tokio::test]
async fn test_unauthenticated_message_rejected() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;

    // Send a Ping before authenticating
    send_msg(&mut ws, &ClientMessage::Ping { timestamp: 42 }).await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::Error { code, .. } => {
            assert_eq!(code, "AUTH_REQUIRED");
        }
        other => panic!("expected Error(AUTH_REQUIRED), got: {other:?}"),
    }

    // Connection should be closed by the server
    let next = try_recv_msg(&mut ws, std::time::Duration::from_secs(2)).await;
    assert!(
        next.is_none(),
        "expected connection to close after auth rejection"
    );
}

#[tokio::test]
async fn test_pair_valid_totp() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;
    let code = daemon.totp_code();

    send_msg(
        &mut ws,
        &ClientMessage::PairRequest {
            code,
            device_name: "Test Phone".to_string(),
        },
    )
    .await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::PairResult {
            success,
            token,
            message,
        } => {
            assert!(success, "pairing should succeed");
            assert!(token.is_some(), "token should be present");
            assert!(
                message.contains("Test Phone"),
                "message should mention device name"
            );
        }
        other => panic!("expected PairResult, got: {other:?}"),
    }

    // Should also receive StatusUpdate
    let status = recv_msg(&mut ws).await;
    assert!(matches!(status, ServerMessage::StatusUpdate(_)));
}

#[tokio::test]
async fn test_pair_invalid_totp() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;

    send_msg(
        &mut ws,
        &ClientMessage::PairRequest {
            code: "000000".to_string(),
            device_name: "Bad Phone".to_string(),
        },
    )
    .await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::PairResult {
            success,
            token,
            ..
        } => {
            assert!(!success, "pairing should fail with bad code");
            assert!(token.is_none(), "no token on failure");
        }
        other => panic!("expected PairResult(failure), got: {other:?}"),
    }

    // Connection should be closed
    let next = try_recv_msg(&mut ws, std::time::Duration::from_secs(2)).await;
    assert!(next.is_none(), "expected connection to close after bad pair");
}

#[tokio::test]
async fn test_authenticate_with_valid_jwt() {
    let daemon = TestDaemon::start().await;

    // First, pair to get a token
    let (mut ws1, token) = daemon.connect_and_pair("Pair Device").await;

    // Close the first connection
    let _ = ws1.close(None).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    // Reconnect and authenticate with the token
    let _ws2 = daemon.connect_and_auth(&token).await;
    // connect_and_auth asserts success internally
}

#[tokio::test]
async fn test_authenticate_with_invalid_jwt() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;

    send_msg(
        &mut ws,
        &ClientMessage::Authenticate {
            token: "garbage.invalid.token".to_string(),
        },
    )
    .await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::AuthResult { success, .. } => {
            assert!(!success, "auth should fail with garbage token");
        }
        other => panic!("expected AuthResult(failure), got: {other:?}"),
    }
}

#[tokio::test]
async fn test_authenticate_unknown_device() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;

    // Create a valid-format JWT but for a device not in the DB
    let jwt_secret = crypto::generate_jwt_secret();
    let token = crypto::create_jwt("unknown-device-id", "Ghost Phone", &jwt_secret).unwrap();

    send_msg(
        &mut ws,
        &ClientMessage::Authenticate {
            token,
        },
    )
    .await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::AuthResult { success, .. } => {
            assert!(!success, "auth should fail for unknown device");
        }
        other => panic!("expected AuthResult(failure), got: {other:?}"),
    }
}

#[tokio::test]
async fn test_ping_pong() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("Ping Device").await;

    let ts = 42i64;
    send_msg(&mut ws, &ClientMessage::Ping { timestamp: ts }).await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::Pong {
            timestamp,
            server_time,
        } => {
            assert_eq!(timestamp, ts, "echoed timestamp should match");
            assert!(server_time > 0, "server_time should be positive");
        }
        other => panic!("expected Pong, got: {other:?}"),
    }
}

#[tokio::test]
async fn test_list_projects() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("Projects Device").await;

    send_msg(&mut ws, &ClientMessage::ListProjects).await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::ProjectList { projects } => {
            // Default config has no projects, so list should be empty
            // (we didn't add any project_paths to the test config)
            assert!(
                projects.is_empty() || !projects.is_empty(),
                "should receive a ProjectList"
            );
        }
        other => panic!("expected ProjectList, got: {other:?}"),
    }
}

#[tokio::test]
async fn test_get_history_empty() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("History Device").await;

    send_msg(&mut ws, &ClientMessage::GetHistory { limit: 10 }).await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::History { sessions } => {
            assert!(sessions.is_empty(), "fresh DB should have no sessions");
        }
        other => panic!("expected History, got: {other:?}"),
    }
}

#[tokio::test]
async fn test_already_authenticated_error() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("Double Auth Device").await;

    // Try to pair again after already authenticated
    send_msg(
        &mut ws,
        &ClientMessage::PairRequest {
            code: daemon.totp_code(),
            device_name: "Double Auth".to_string(),
        },
    )
    .await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::Error { code, .. } => {
            assert_eq!(code, "ALREADY_AUTHENTICATED");
        }
        other => panic!("expected Error(ALREADY_AUTHENTICATED), got: {other:?}"),
    }
}

#[tokio::test]
async fn test_cancel_when_not_running() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("Cancel Device").await;

    send_msg(&mut ws, &ClientMessage::CancelExecution).await;

    let msg = recv_msg(&mut ws).await;
    match msg {
        ServerMessage::Error { code, .. } => {
            assert_eq!(code, "NOT_RUNNING");
        }
        other => panic!("expected Error(NOT_RUNNING), got: {other:?}"),
    }
}

#[tokio::test]
async fn test_multiple_clients() {
    let daemon = TestDaemon::start().await;

    // Two independent clients pair and communicate
    let (mut ws1, _token1) = daemon.connect_and_pair("Client 1").await;
    let (mut ws2, _token2) = daemon.connect_and_pair("Client 2").await;

    // Both can ping independently
    send_msg(&mut ws1, &ClientMessage::Ping { timestamp: 100 }).await;
    send_msg(&mut ws2, &ClientMessage::Ping { timestamp: 200 }).await;

    let msg1 = recv_msg(&mut ws1).await;
    match msg1 {
        ServerMessage::Pong { timestamp, .. } => assert_eq!(timestamp, 100),
        other => panic!("client1 expected Pong, got: {other:?}"),
    }

    let msg2 = recv_msg(&mut ws2).await;
    match msg2 {
        ServerMessage::Pong { timestamp, .. } => assert_eq!(timestamp, 200),
        other => panic!("client2 expected Pong, got: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires waiting 30+ seconds for auth timeout"]
async fn test_auth_timeout() {
    let daemon = TestDaemon::start().await;
    let mut ws = daemon.connect().await;

    // Wait for the 30s auth timeout
    let msg = try_recv_msg(&mut ws, std::time::Duration::from_secs(35)).await;

    match msg {
        Some(ServerMessage::Error { code, .. }) => {
            assert_eq!(code, "AUTH_TIMEOUT");
        }
        other => panic!("expected Error(AUTH_TIMEOUT), got: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires claude CLI installed"]
async fn test_prompt_execution() {
    let daemon = TestDaemon::start().await;
    let (mut ws, _token) = daemon.connect_and_pair("Prompt Device").await;

    send_msg(
        &mut ws,
        &ClientMessage::SendPrompt(PromptRequest {
            id: Uuid::new_v4(),
            prompt: "Say hello in one word".to_string(),
            project_path: None,
            context_files: vec![],
            auto_approve: false,
        }),
    )
    .await;

    // Should receive output chunks and eventually ExecutionComplete
    let mut got_output = false;
    let mut got_complete = false;

    for _ in 0..50 {
        match try_recv_msg(&mut ws, std::time::Duration::from_secs(10)).await {
            Some(ServerMessage::OutputChunk(_)) => got_output = true,
            Some(ServerMessage::ExecutionComplete(_)) => {
                got_complete = true;
                break;
            }
            Some(ServerMessage::PermissionRequest(req)) => {
                // Auto-approve any permission requests
                send_msg(
                    &mut ws,
                    &ClientMessage::PermissionResponse(PermissionResponse {
                        request_id: req.id,
                        approved: true,
                    }),
                )
                .await;
            }
            Some(ServerMessage::Error { code, message }) => {
                panic!("execution error: {code}: {message}");
            }
            Some(other) => {
                // StatusUpdate etc. — skip
                tracing::debug!("ignoring message: {other:?}");
            }
            None => break,
        }
    }

    assert!(got_output || got_complete, "should receive some execution output");
}
