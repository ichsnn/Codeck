use crate::storage::Storage;
use codeck_core::config::DaemonConfig;
use codeck_core::protocol::ServerMessage;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Handle for sending messages to a connected client
#[derive(Debug, Clone)]
pub struct ClientHandle {
    pub id: Uuid,
    pub tx: mpsc::UnboundedSender<ServerMessage>,
    pub device_id: Option<String>,
}

/// Tracks a pending permission request waiting for a response
pub struct PendingPermission {
    pub tx: oneshot::Sender<bool>,
}

/// Tracks the currently running execution
pub struct ExecutionState {
    pub session_id: Uuid,
    pub prompt: String,
    /// Send to this channel to signal cancellation
    pub cancel_tx: oneshot::Sender<()>,
}

/// Shared application state passed to all handlers
pub struct AppState {
    pub config: DaemonConfig,
    pub connected_clients: RwLock<HashMap<Uuid, ClientHandle>>,
    pub active_execution: RwLock<Option<ExecutionState>>,
    pub active_project: RwLock<Option<String>>,
    pub pending_permissions: RwLock<HashMap<Uuid, PendingPermission>>,
    pub start_time: chrono::DateTime<chrono::Utc>,
    pub storage: Storage,
    pub shutdown: CancellationToken,
}

impl AppState {
    pub fn new(config: DaemonConfig, storage: Storage) -> Arc<Self> {
        let active_project = config.project_paths.first().cloned();
        Arc::new(Self {
            config,
            connected_clients: RwLock::new(HashMap::new()),
            active_execution: RwLock::new(None),
            active_project: RwLock::new(active_project),
            pending_permissions: RwLock::new(HashMap::new()),
            start_time: chrono::Utc::now(),
            storage,
            shutdown: CancellationToken::new(),
        })
    }

    /// Broadcast a message to all connected clients
    pub async fn broadcast(&self, msg: &ServerMessage) {
        let clients = self.connected_clients.read().await;
        let json = match serde_json::to_string(msg) {
            Ok(j) => j,
            Err(e) => {
                tracing::error!("failed to serialize broadcast message: {e}");
                return;
            }
        };
        tracing::debug!("broadcasting to {} clients: {}", clients.len(), &json[..json.len().min(200)]);
        for client in clients.values() {
            if client.tx.send(msg.clone()).is_err() {
                tracing::warn!("client {} channel closed", client.id);
            }
        }
    }

    /// Signal all tasks to shut down and close client channels
    pub async fn shutdown(&self) {
        self.shutdown.cancel();
        // Dropping senders closes channels, causing writer tasks to exit
        let mut clients = self.connected_clients.write().await;
        clients.clear();
    }

    /// Build a DaemonStatus snapshot
    pub async fn status(&self) -> codeck_core::protocol::DaemonStatus {
        let uptime = (chrono::Utc::now() - self.start_time).num_seconds().max(0) as u64;
        let clients = self.connected_clients.read().await;
        let execution = self.active_execution.read().await;
        let project = self.active_project.read().await;

        codeck_core::protocol::DaemonStatus {
            version: env!("CARGO_PKG_VERSION").to_string(),
            uptime_secs: uptime,
            active_project: project.clone(),
            claude_code_running: execution.is_some(),
            connected_devices: clients.len() as u32,
        }
    }
}
