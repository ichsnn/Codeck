use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Protocol version for compatibility check
pub const PROTOCOL_VERSION: u32 = 1;

// ── Client → Daemon ──────────────────────────────────────────────

/// Messages sent from Mobile to Daemon
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ClientMessage {
    /// Send prompt to Claude Code
    SendPrompt(PromptRequest),

    /// Respond to permission request
    PermissionResponse(PermissionResponse),

    /// Request list of project directories
    ListProjects,

    /// Switch active project
    SwitchProject { path: String },

    /// Request session history
    GetHistory { limit: u32 },

    /// Cancel current execution
    CancelExecution,

    /// Ping for heartbeat
    Ping { timestamp: i64 },

    /// Pairing request with TOTP code
    PairRequest { code: String, device_name: String },

    /// Auth with existing token
    Authenticate { token: String },
}

// ── Daemon → Client ──────────────────────────────────────────────

/// Messages sent from Daemon to Mobile
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ServerMessage {
    /// Streaming output chunk from Claude Code
    OutputChunk(OutputChunk),

    /// Claude Code is requesting permission
    PermissionRequest(PermissionRequest),

    /// Execution finished, here's the summary
    ExecutionComplete(ExecutionSummary),

    /// File changes detected
    FileChanges(Vec<FileChange>),

    /// Project list response
    ProjectList { projects: Vec<ProjectInfo> },

    /// Session history response
    History { sessions: Vec<SessionRecord> },

    /// Connection status update
    StatusUpdate(DaemonStatus),

    /// Error message
    Error { code: String, message: String },

    /// Pong response
    Pong { timestamp: i64, server_time: i64 },

    /// Pairing result
    PairResult {
        success: bool,
        token: Option<String>,
        message: String,
    },

    /// Auth result
    AuthResult { success: bool, message: String },
}

// ── Payload Structs ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptRequest {
    pub id: Uuid,
    pub prompt: String,
    pub project_path: Option<String>,
    pub context_files: Vec<String>,
    pub auto_approve: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputChunk {
    pub session_id: Uuid,
    pub content: String,
    pub chunk_type: ChunkType,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChunkType {
    Stdout,
    Stderr,
    Thinking,
    Code,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: Uuid,
    pub session_id: Uuid,
    pub action: String,
    pub detail: String,
    pub risk_level: RiskLevel,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    pub fn severity(&self) -> u8 {
        match self {
            RiskLevel::Low => 0,
            RiskLevel::Medium => 1,
            RiskLevel::High => 2,
            RiskLevel::Critical => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionResponse {
    pub request_id: Uuid,
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionSummary {
    pub session_id: Uuid,
    pub prompt: String,
    pub files_changed: Vec<FileChange>,
    pub duration_ms: u64,
    pub success: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub change_type: ChangeType,
    pub diff: Option<String>,
    pub lines_added: u32,
    pub lines_removed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChangeType {
    Created,
    Modified,
    Deleted,
    Renamed { from: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    pub last_used: Option<DateTime<Utc>>,
    pub git_branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: Uuid,
    pub prompt: String,
    pub timestamp: DateTime<Utc>,
    pub files_changed: u32,
    pub success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub version: String,
    pub uptime_secs: u64,
    pub active_project: Option<String>,
    pub claude_code_running: bool,
    pub connected_devices: u32,
}
