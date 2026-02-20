# CodeBridge — Implementation Plan for Claude Code

> **Dokumen ini adalah instruksi lengkap untuk Claude Code agar bisa membangun aplikasi CodeBridge dari nol.**
> Copy-paste seluruh dokumen ini sebagai prompt awal, atau gunakan sebagai CLAUDE.md di root project.

---

## 📋 Project Overview

**CodeBridge** adalah remote controller untuk Claude Code. Aplikasi ini memungkinkan user mengirim prompt dari HP (mobile), menjalankannya di PC/Laptop yang menjalankan Claude Code, dan meng-approve/reject hasil — semua tanpa harus stay di depan komputer.

### Arsitektur Utama

```
📱 Flutter Mobile App
    │
    ├── Wi-Fi/LAN (WebSocket WSS) ──── primary
    └── Bluetooth (BLE GATT) ───────── fallback
    │
🦀 Rust Relay Daemon (PC/Laptop)
    │
    ├── portable-pty ──→ 🤖 Claude Code CLI
    └── notify ────────→ 📂 Project Workspace
```

### Tech Stack

| Komponen | Teknologi |
|----------|-----------|
| Relay Daemon | Rust (tokio async runtime) |
| Mobile App | Flutter + Rust FFI (flutter_rust_bridge) |
| Shared Core | Rust library (protocol, crypto, parsing) |
| Koneksi Primary | WebSocket (tokio-tungstenite + rustls) |
| Koneksi Fallback | BLE (btleplug) |
| Discovery | mDNS (mdns-sd) |
| Terminal Control | portable-pty |
| File Watching | notify crate |
| Diff Engine | similar crate |
| Auth | X25519 key exchange + JWT + TOTP |
| Storage | SQLite (rusqlite) |
| Git Integration | git2 crate |

---

## 🏗️ Project Structure

Buat Cargo workspace dengan struktur berikut:

```
codebridge/
├── Cargo.toml                        # Workspace manifest
├── README.md
├── .gitignore
│
├── crates/
│   ├── codebridge-core/              # Shared library
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                # Re-exports
│   │       ├── protocol.rs           # Message types & serde
│   │       ├── crypto.rs             # X25519, JWT, TOTP
│   │       └── config.rs             # Shared configuration types
│   │
│   ├── codebridge-daemon/            # Relay daemon binary
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs               # CLI entry (clap)
│   │       ├── server.rs             # WebSocket server
│   │       ├── ble.rs                # BLE GATT peripheral
│   │       ├── discovery.rs          # mDNS broadcast
│   │       ├── pty_manager.rs        # Spawn & manage Claude Code
│   │       ├── permission.rs         # Permission prompt detection
│   │       ├── watcher.rs            # File change detection & diff
│   │       ├── session.rs            # Session management
│   │       └── storage.rs            # SQLite persistence
│   │
│   └── codebridge-mobile-ffi/        # FFI for Flutter
│       ├── Cargo.toml
│       └── src/
│           └── lib.rs                # flutter_rust_bridge exports
│
└── mobile/                           # Flutter app (Phase 2)
    ├── pubspec.yaml
    └── lib/
        ├── main.dart
        ├── screens/
        ├── widgets/
        └── services/
```

---

## 🚀 PHASE 1: Rust Core Library (`codebridge-core`)

> Ini adalah foundation. Semua tipe data, protocol, dan cryptography didefinisikan di sini.

### 1.1 Workspace Cargo.toml

```toml
[workspace]
resolver = "2"
members = [
    "crates/codebridge-core",
    "crates/codebridge-daemon",
    "crates/codebridge-mobile-ffi",
]

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "MIT"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
anyhow = "1"
thiserror = "2"
```

### 1.2 `codebridge-core/Cargo.toml`

```toml
[package]
name = "codebridge-core"
version.workspace = true
edition.workspace = true

[dependencies]
serde.workspace = true
serde_json.workspace = true
thiserror.workspace = true
chrono = { version = "0.4", features = ["serde"] }
uuid = { version = "1", features = ["v4", "serde"] }
jsonwebtoken = "9"
x25519-dalek = { version = "2", features = ["static_secrets"] }
rand = "0.8"
totp-rs = { version = "5", features = ["gen_secret"] }
base64 = "0.22"
```

### 1.3 `protocol.rs` — Message Protocol

Definisikan semua message types yang digunakan antara mobile dan daemon.

```rust
// crates/codebridge-core/src/protocol.rs

use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Versi protocol untuk compatibility check
pub const PROTOCOL_VERSION: u32 = 1;

/// Pesan dari Mobile → Daemon
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ClientMessage {
    /// Kirim prompt ke Claude Code
    SendPrompt(PromptRequest),

    /// Respond ke permission request
    PermissionResponse(PermissionResponse),

    /// Request list project directories
    ListProjects,

    /// Switch active project
    SwitchProject { path: String },

    /// Request session history
    GetHistory { limit: u32 },

    /// Cancel current execution
    CancelExecution,

    /// Ping untuk heartbeat
    Ping { timestamp: i64 },

    /// Pairing request dengan TOTP code
    PairRequest { code: String, device_name: String },

    /// Auth dengan existing token
    Authenticate { token: String },
}

/// Pesan dari Daemon → Mobile
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ServerMessage {
    /// Streaming output chunk dari Claude Code
    OutputChunk(OutputChunk),

    /// Claude Code meminta permission
    PermissionRequest(PermissionRequest),

    /// Execution selesai, kirim summary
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
    PairResult { success: bool, token: Option<String>, message: String },

    /// Auth result
    AuthResult { success: bool, message: String },
}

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
    pub action: String,        // e.g. "Edit file", "Run command"
    pub detail: String,        // e.g. "src/main.rs", "npm install"
    pub risk_level: RiskLevel,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RiskLevel {
    Low,      // Read file, list directory
    Medium,   // Edit file, create file
    High,     // Run command, delete file
    Critical, // System command, install package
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
```

### 1.4 `crypto.rs` — Security

```rust
// crates/codebridge-core/src/crypto.rs

// Implementasikan:
// 1. generate_keypair() -> (StaticSecret, PublicKey) menggunakan x25519-dalek
// 2. derive_shared_secret(our_secret, their_public) -> SharedSecret
// 3. generate_totp_code() -> String (6 digit) menggunakan totp-rs
// 4. verify_totp_code(secret, code) -> bool
// 5. create_jwt(device_id, secret) -> String menggunakan jsonwebtoken
// 6. verify_jwt(token, secret) -> Result<Claims>
//
// JWT Claims harus include:
// - device_id: String
// - device_name: String
// - issued_at: i64
// - expires_at: i64 (default 30 hari)
```

### 1.5 `config.rs` — Configuration Types

```rust
// crates/codebridge-core/src/config.rs

// Definisikan:
// 1. DaemonConfig struct:
//    - host: String (default "0.0.0.0")
//    - port: u16 (default 7878)
//    - enable_ble: bool (default true)
//    - enable_mdns: bool (default true)
//    - auto_approve_rules: Vec<AutoApproveRule>
//    - permission_timeout_secs: u64 (default 300)
//    - project_paths: Vec<String>
//    - db_path: String (default "~/.codebridge/codebridge.db")
//
// 2. AutoApproveRule struct:
//    - pattern: String (glob pattern for file/command)
//    - action: ApproveAction (Allow/Deny)
//    - risk_level_max: RiskLevel
//
// 3. Implementasi load/save config dari TOML file (~/.codebridge/config.toml)
//    Gunakan crate `toml` dan `dirs` untuk home directory
```

---

## 🚀 PHASE 2: Relay Daemon (`codebridge-daemon`)

> Ini adalah core application — background service di PC yang menjembatani mobile dan Claude Code.

### 2.1 `codebridge-daemon/Cargo.toml`

```toml
[package]
name = "codebridge-daemon"
version.workspace = true
edition.workspace = true

[[bin]]
name = "codebridge"
path = "src/main.rs"

[dependencies]
codebridge-core = { path = "../codebridge-core" }
serde.workspace = true
serde_json.workspace = true
tokio.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
anyhow.workspace = true
thiserror.workspace = true

# CLI
clap = { version = "4", features = ["derive"] }

# WebSocket
tokio-tungstenite = { version = "0.24", features = ["rustls-tls-native-roots"] }

# Terminal
portable-pty = "0.8"

# Bluetooth
btleplug = "0.11"

# Discovery
mdns-sd = "0.11"

# File watching
notify = { version = "7", features = ["macos_fsevent"] }

# Diff
similar = "2"

# Git
git2 = "0.19"

# Database
rusqlite = { version = "0.32", features = ["bundled"] }

# Regex for permission detection
regex = "1"

# Misc
dirs = "5"
hostname = "0.4"
chrono = { version = "0.4", features = ["serde"] }
uuid = { version = "1", features = ["v4"] }
futures-util = "0.3"
```

### 2.2 `main.rs` — CLI Entry Point

```rust
// crates/codebridge-daemon/src/main.rs

// Gunakan clap derive untuk CLI:
//
// Commands:
//   codebridge serve [--port 7878] [--no-ble] [--no-mdns] [--project <path>]
//     → Start daemon. Print banner, listen connections.
//
//   codebridge pair --show-code
//     → Generate dan tampilkan pairing code di terminal.
//
//   codebridge status
//     → Tampilkan daemon status (running/stopped, connected devices, active project).
//
//   codebridge config [--set key=value] [--get key] [--list]
//     → Manage configuration.
//
//   codebridge projects [add <path>] [remove <path>] [list]
//     → Manage project directories.
//
// Flow untuk `serve`:
// 1. Load config dari ~/.codebridge/config.toml (buat default jika tidak ada)
// 2. Init SQLite database
// 3. Print banner:
//    "🦀 CodeBridge Daemon v0.1.0"
//    "📡 WebSocket listening on wss://0.0.0.0:7878"
//    "🔵 BLE GATT peripheral active" (jika enabled)
//    "📢 mDNS broadcasting: codebridge._ws._tcp.local"
//    "⏳ Waiting for mobile client..."
// 4. Spawn tasks: WebSocket server, BLE server, mDNS advertiser
// 5. Await shutdown signal (Ctrl+C)
```

### 2.3 `server.rs` — WebSocket Server

```rust
// crates/codebridge-daemon/src/server.rs

// Implementasi WebSocket server:
//
// 1. async fn start_ws_server(config, app_state) -> Result<()>
//    - Bind TcpListener pada config.port
//    - Accept koneksi, upgrade ke WebSocket
//    - Untuk setiap koneksi:
//      a. Pertama, expect ClientMessage::Authenticate atau ClientMessage::PairRequest
//      b. Jika PairRequest: verifikasi TOTP code, jika valid → generate JWT, kirim PairResult
//      c. Jika Authenticate: verify JWT, jika valid → kirim AuthResult
//      d. Setelah authenticated, masuk ke main message loop
//
// 2. async fn handle_client(ws_stream, app_state) -> Result<()>
//    - Split stream ke (sink, stream)
//    - Spawn 2 tasks:
//      a. Reader: baca ClientMessage dari stream, dispatch ke handler
//      b. Writer: terima ServerMessage dari channel, kirim ke sink
//    - Handle messages:
//      - SendPrompt → forward ke pty_manager
//      - PermissionResponse → forward ke pty_manager
//      - ListProjects → query dari storage
//      - SwitchProject → update active project
//      - CancelExecution → kill pty process
//      - Ping → respond Pong
//
// 3. AppState (shared state dengan Arc<RwLock>):
//    - config: DaemonConfig
//    - active_sessions: HashMap<Uuid, Session>
//    - connected_clients: Vec<ClientHandle>
//    - pty_manager: PtyManager
//    - storage: Storage
//    - active_project: Option<String>
//
// Penting:
// - Gunakan tokio::sync::broadcast untuk broadcast output ke semua connected clients
// - Gunakan tokio::sync::mpsc untuk send messages ke specific client
// - Implement heartbeat: kirim Ping setiap 5 detik, disconnect jika tidak ada Pong dalam 15 detik
```

### 2.4 `pty_manager.rs` — Claude Code Process Management ⭐ CRITICAL

```rust
// crates/codebridge-daemon/src/pty_manager.rs

// Ini adalah komponen PALING PENTING. Mengelola spawn dan interaksi dengan Claude Code CLI.
//
// Struct PtyManager:
//   - active_pty: Option<PtySession>
//   - output_tx: broadcast::Sender<OutputChunk>
//   - permission_tx: mpsc::Sender<PermissionRequest>
//   - permission_rx: mpsc::Receiver<PermissionResponse>
//
// 1. async fn spawn_claude(prompt: &str, working_dir: &str) -> Result<PtySession>
//    - Gunakan portable_pty::CommandBuilder::new("claude")
//    - Set working directory
//    - Spawn child process via PtyPair
//    - Pipe prompt ke stdin writer
//    - Return PtySession { reader, writer, child }
//
// 2. async fn stream_output(pty_session, output_tx) -> Result<()>
//    - Loop: baca dari pty reader (async, buffer 1024 bytes)
//    - Strip ANSI escape codes (atau keep untuk rich rendering)
//    - Parse output untuk detect:
//      a. Permission prompts (lihat permission.rs)
//      b. Completion markers
//      c. Error messages
//    - Kirim OutputChunk via broadcast channel
//    - Jika detect permission → kirim PermissionRequest, wait for response
//
// 3. async fn send_permission_response(approved: bool)
//    - Write "y\n" atau "n\n" ke pty stdin writer
//
// 4. async fn cancel()
//    - Send SIGTERM ke child process
//    - Wait 5 seconds
//    - Jika masih running, SIGKILL
//
// Edge cases:
// - Claude Code bisa output sangat panjang → implement ring buffer (max 10MB)
// - Process bisa crash → detect exit, notify mobile
// - Multiple prompts → queue system, satu per satu
//
// PENTING: portable-pty synchronous read perlu di-wrap dalam tokio::task::spawn_blocking
// untuk tidak block async runtime.
```

### 2.5 `permission.rs` — Permission Detection

```rust
// crates/codebridge-daemon/src/permission.rs

// Detect ketika Claude Code meminta permission dari terminal output.
//
// Claude Code biasanya menampilkan prompt seperti:
//   "Do you want to proceed? (y/n)"
//   "Allow edit to src/main.rs? (y/n)"
//   "Run command: npm install? (y/n)"
//
// Implementasi:
//
// 1. Buat regex patterns untuk mendeteksi permission prompts:
//    - r"(?i)(do you want to|allow|proceed|confirm|approve).*\(y/n\)"
//    - r"(?i)(edit|write|create|delete|run|execute|install).*\?"
//    - Patterns bisa di-configure via config
//
// 2. fn detect_permission(output: &str) -> Option<PermissionInfo>
//    - Parse output line by line
//    - Match against patterns
//    - Extract: action type, target file/command, risk level
//    - Return PermissionInfo { action, detail, risk_level }
//
// 3. fn classify_risk(action: &str, detail: &str) -> RiskLevel
//    - Read file → Low
//    - Edit/Create file → Medium
//    - Run command → High
//    - System command (sudo, rm -rf, etc.) → Critical
//
// 4. fn should_auto_approve(permission: &PermissionInfo, rules: &[AutoApproveRule]) -> bool
//    - Check against auto-approve rules dari config
//    - Jika match dan risk level <= max → auto approve
```

### 2.6 `watcher.rs` — File Change Detection

```rust
// crates/codebridge-daemon/src/watcher.rs

// Monitor file changes di project workspace dan compute diffs.
//
// 1. async fn start_watcher(project_path: &str, tx: mpsc::Sender<Vec<FileChange>>)
//    - Gunakan notify::RecommendedWatcher
//    - Watch project_path recursively
//    - Debounce events (500ms) untuk menghindari spam
//    - Ignore: .git/, node_modules/, target/, .DS_Store
//    - Pada setiap batch event:
//      a. Group by file path
//      b. Untuk setiap changed file, compute diff
//      c. Kirim Vec<FileChange> via channel
//
// 2. fn compute_diff(path: &str, old_content: &str, new_content: &str) -> String
//    - Gunakan similar::TextDiff
//    - Generate unified diff format
//    - Return diff string
//
// 3. Pre-execution snapshot:
//    - Sebelum Claude Code dijalankan, snapshot semua file di project
//    - Setelah selesai, compare dengan current state
//    - Ini memberikan accurate diff of what changed
//
// 4. fn get_git_diff(project_path: &str) -> Result<Vec<FileChange>>
//    - Gunakan git2 crate
//    - Get unstaged changes
//    - Lebih reliable daripada file watcher untuk final summary
```

### 2.7 `discovery.rs` — mDNS Service Broadcasting

```rust
// crates/codebridge-daemon/src/discovery.rs

// Broadcast daemon sebagai mDNS service agar mobile bisa auto-discover.
//
// 1. async fn start_mdns_broadcast(port: u16) -> Result<()>
//    - Service type: "_codebridge._tcp.local."
//    - Service name: hostname dari PC
//    - Port: config.port
//    - TXT records:
//      - "version=0.1.0"
//      - "protocol=1"
//      - "hostname=<hostname>"
//    - Register service, keep alive
//
// 2. Gunakan mdns-sd crate:
//    - ServiceDaemon::new(ServiceType::new("_codebridge", "_tcp"))
//    - Register service info
//    - Daemon runs in background
```

### 2.8 `ble.rs` — Bluetooth Low Energy

```rust
// crates/codebridge-daemon/src/ble.rs

// BLE GATT peripheral mode (daemon sebagai server).
// Ini adalah FALLBACK jika Wi-Fi tidak tersedia.
//
// GATT Service Design:
//   Service UUID: "CB000001-XXXX-XXXX-XXXX-XXXXXXXXXXXX" (custom)
//   Characteristics:
//     1. PROMPT_CHAR (Write): Mobile kirim prompt
//     2. OUTPUT_CHAR (Notify): Daemon stream output
//     3. PERMISSION_CHAR (Notify+Write): Permission request/response
//     4. STATUS_CHAR (Read): Daemon status
//
// Implementasi:
// 1. Init btleplug adapter
// 2. Create GATT service dengan characteristics di atas
// 3. Start advertising
// 4. Handle connections:
//    - On write to PROMPT_CHAR → decode, forward ke pty_manager
//    - On output from pty → notify via OUTPUT_CHAR (chunk 20 bytes MTU)
//    - On permission request → notify via PERMISSION_CHAR
//    - On write to PERMISSION_CHAR → forward response
//
// CATATAN: BLE throughput rendah (~20 bytes per packet).
// Perlu implement:
// - Chunking: split large messages
// - Compression: zstd compress sebelum kirim
// - Message framing: length-prefix protocol
//
// Ini bisa di-skip di MVP dan implement later. Prioritas: WebSocket dulu.
```

### 2.9 `storage.rs` — SQLite Persistence

```rust
// crates/codebridge-daemon/src/storage.rs

// SQLite database untuk persist data.
// DB path: ~/.codebridge/codebridge.db
//
// Tables:
//
// CREATE TABLE paired_devices (
//     id TEXT PRIMARY KEY,
//     device_name TEXT NOT NULL,
//     public_key BLOB NOT NULL,
//     jwt_secret TEXT NOT NULL,
//     paired_at TEXT NOT NULL,
//     last_seen_at TEXT
// );
//
// CREATE TABLE sessions (
//     id TEXT PRIMARY KEY,
//     project_path TEXT NOT NULL,
//     prompt TEXT NOT NULL,
//     output TEXT,
//     files_changed TEXT,  -- JSON array
//     success INTEGER NOT NULL DEFAULT 0,
//     duration_ms INTEGER,
//     created_at TEXT NOT NULL
// );
//
// CREATE TABLE projects (
//     path TEXT PRIMARY KEY,
//     name TEXT NOT NULL,
//     last_used_at TEXT,
//     auto_approve_rules TEXT  -- JSON
// );
//
// Implementasi:
// 1. fn init_db(path: &str) -> Result<Connection>  -- create tables if not exist
// 2. fn save_paired_device(...)
// 3. fn get_paired_device(device_id: &str) -> Option<PairedDevice>
// 4. fn save_session(...)
// 5. fn get_sessions(project_path: &str, limit: u32) -> Vec<SessionRecord>
// 6. fn save_project(...)
// 7. fn get_projects() -> Vec<ProjectInfo>
```

### 2.10 `session.rs` — Session Management

```rust
// crates/codebridge-daemon/src/session.rs

// Manage lifecycle dari sebuah prompt execution session.
//
// Session Flow:
// 1. Receive prompt dari mobile
// 2. Create Session { id, prompt, project_path, started_at }
// 3. Snapshot project files (pre-execution)
// 4. Spawn Claude Code via pty_manager
// 5. Stream output ke mobile
// 6. Handle permission requests
// 7. On completion:
//    a. Compute file diffs (post vs pre snapshot, atau git diff)
//    b. Build ExecutionSummary
//    c. Save session ke SQLite
//    d. Send summary ke mobile
//
// Struct Session:
//   - id: Uuid
//   - prompt: String
//   - project_path: String
//   - started_at: DateTime<Utc>
//   - pre_snapshot: HashMap<PathBuf, String>  -- file contents before execution
//   - output_buffer: Vec<OutputChunk>
//   - status: SessionStatus (Running, WaitingPermission, Completed, Failed, Cancelled)
```

---

## 🚀 PHASE 3: Flutter Mobile App

> Setelah daemon berjalan dan bisa di-test via wscat/websocat, buat mobile app.

### 3.1 Flutter Project Setup

```yaml
# mobile/pubspec.yaml
name: codebridge_mobile
description: Remote controller for Claude Code

dependencies:
  flutter:
    sdk: flutter
  # Networking
  web_socket_channel: ^3.0.0
  # BLE
  flutter_blue_plus: ^1.31.0
  # mDNS Discovery
  multicast_dns: ^0.3.2
  # State Management
  riverpod: ^2.5.0
  flutter_riverpod: ^2.5.0
  # Local Storage
  shared_preferences: ^2.2.0
  # Notifications
  flutter_local_notifications: ^17.0.0
  # UI
  google_fonts: ^6.1.0
  flutter_markdown: ^0.7.0
  # Rust FFI
  flutter_rust_bridge: ^2.0.0
  # Utils
  uuid: ^4.0.0
```

### 3.2 Screens

```
lib/
├── main.dart                  # App entry, MaterialApp, routing
├── screens/
│   ├── discovery_screen.dart  # Scan & pair dengan daemon
│   ├── home_screen.dart       # Main screen: status, prompt input, quick actions
│   ├── prompt_screen.dart     # Full prompt editor + context files
│   ├── output_screen.dart     # Live streaming output dari Claude Code
│   ├── diff_screen.dart       # File changes + diff viewer
│   ├── history_screen.dart    # Session history list
│   ├── projects_screen.dart   # Manage project directories
│   └── settings_screen.dart   # Auto-approve rules, connection settings
├── widgets/
│   ├── terminal_view.dart     # Rich terminal output renderer
│   ├── diff_view.dart         # Inline diff viewer (green/red lines)
│   ├── file_tree.dart         # File tree widget
│   ├── permission_dialog.dart # Accept/Reject dialog
│   ├── connection_badge.dart  # Status indicator (connected/disconnected)
│   └── prompt_templates.dart  # Quick prompt template selector
└── services/
    ├── ws_client.dart         # WebSocket connection manager
    ├── ble_client.dart        # BLE connection manager
    ├── discovery_service.dart # mDNS + BLE scanning
    ├── notification_service.dart # Push & local notifications
    └── auth_service.dart      # Token storage & pairing flow
```

### 3.3 Key Flows di Mobile

**Discovery & Pairing Flow:**
```
1. DiscoveryScreen: scan mDNS + BLE
2. Tampilkan list devices found
3. User tap device → prompt input 6-digit code
4. Kirim PairRequest via WS/BLE
5. Receive PairResult → save JWT token
6. Navigate ke HomeScreen
```

**Prompt → Execute Flow:**
```
1. HomeScreen: user ketik prompt (atau pilih template)
2. Tap "Send" → navigate ke OutputScreen
3. OutputScreen: connect WS, kirim SendPrompt
4. Receive OutputChunk stream → render real-time
5. Jika PermissionRequest:
   a. Show dialog/notification
   b. User tap Accept/Reject
   c. Kirim PermissionResponse
6. Receive ExecutionComplete → show summary
7. Tap "View Changes" → DiffScreen
```

**Permission Notification (background):**
```
1. WS receives PermissionRequest
2. Trigger local notification dengan action buttons
3. User tap "Accept" dari notification
4. App kirim PermissionResponse tanpa harus buka app
```

---

## 🚀 PHASE 4: Mobile FFI (`codebridge-mobile-ffi`)

> Shared Rust core yang di-compile ke native library dan dipanggil dari Flutter.

```rust
// crates/codebridge-mobile-ffi/src/lib.rs

// Expose fungsi-fungsi dari codebridge-core ke Flutter via flutter_rust_bridge:
//
// 1. fn encrypt_message(msg: &str, shared_secret: &[u8]) -> Vec<u8>
// 2. fn decrypt_message(data: &[u8], shared_secret: &[u8]) -> String
// 3. fn generate_keypair() -> (Vec<u8>, Vec<u8>)  // (secret, public)
// 4. fn derive_shared_secret(our_secret: &[u8], their_public: &[u8]) -> Vec<u8>
// 5. fn parse_server_message(json: &str) -> ServerMessage
// 6. fn serialize_client_message(msg: ClientMessage) -> String
// 7. fn parse_diff(diff_text: &str) -> DiffResult  // structured diff for UI
//
// Ini OPTIONAL untuk MVP. Bisa langsung pakai Dart serde dulu,
// dan migrate ke Rust FFI later untuk performance.
```

---

## 🚀 PHASE 5: Testing & Polish

### 5.1 Testing Plan

```
1. Unit Tests (Rust):
   - protocol.rs: serialize/deserialize roundtrip
   - crypto.rs: keypair generation, JWT create/verify, TOTP
   - permission.rs: regex detection accuracy
   - watcher.rs: diff computation

2. Integration Tests:
   - Daemon start → WS connect → authenticate → send prompt → receive output
   - Permission flow: send prompt → detect permission → respond → continue
   - Reconnection: disconnect → buffer output → reconnect → receive buffered

3. Manual Testing:
   - Test dengan websocat (CLI WebSocket client) sebelum mobile app ready:
     $ websocat ws://localhost:7878
     {"type":"Authenticate","payload":{"token":"..."}}
     {"type":"SendPrompt","payload":{"id":"...","prompt":"hello","auto_approve":false}}

4. Mobile Testing:
   - Discovery: test di real Wi-Fi network
   - Streaming: test dengan large output
   - Background: test notification saat app di background
```

### 5.2 Error Handling

```
Semua error harus:
1. Di-log via tracing (daemon side)
2. Dikirim ke mobile sebagai ServerMessage::Error
3. Tidak crash daemon — recover gracefully
4. Timeout handling: semua async operations punya timeout

Error categories:
- ConnectionError: WS/BLE connection issues
- AuthError: invalid token, expired, pairing failed
- PtyError: Claude Code crash, spawn failed
- PermissionTimeout: user tidak respond dalam waktu X
- StorageError: SQLite issues
```

---

## 📋 Build & Run Instructions

### Development

```bash
# Clone & setup
git clone <repo>
cd codebridge

# Build daemon
cargo build -p codebridge-daemon

# Run daemon
cargo run -p codebridge-daemon -- serve --port 7878

# Test with websocat
websocat ws://localhost:7878

# Run tests
cargo test --workspace

# Build release
cargo build --release -p codebridge-daemon
# Binary di: target/release/codebridge

# Flutter app
cd mobile
flutter pub get
flutter run
```

### Distribution

```bash
# Linux
cargo build --release --target x86_64-unknown-linux-gnu

# macOS (Intel + Apple Silicon)
cargo build --release --target x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin

# Windows
cargo build --release --target x86_64-pc-windows-msvc

# Install globally
cargo install --path crates/codebridge-daemon
```

---

## ⚠️ Implementation Priority

Kerjakan dalam urutan berikut. Setiap phase harus bisa di-test sebelum lanjut ke phase berikutnya.

### MVP (Phase 1-2): Daemon + WebSocket

```
Priority 1: codebridge-core (protocol.rs + config.rs)
Priority 2: daemon main.rs + server.rs (WebSocket basic)
Priority 3: pty_manager.rs (spawn Claude Code, stream output)
Priority 4: permission.rs (detect & relay permission)
Priority 5: storage.rs (SQLite basic)
Priority 6: session.rs (session lifecycle)
Priority 7: watcher.rs + diff (file changes)
Priority 8: discovery.rs (mDNS)
Priority 9: crypto.rs (auth, pairing)
```

### Post-MVP

```
Priority 10: Flutter mobile app (basic)
Priority 11: Flutter rich UI (diff view, file tree)
Priority 12: BLE support (ble.rs)
Priority 13: Mobile FFI (codebridge-mobile-ffi)
Priority 14: Auto-approve rules
Priority 15: Multi-device support
```

---

## 💡 Tips untuk Claude Code

1. **Mulai dari yang bisa di-test**: Build protocol + daemon + WebSocket dulu. Test pakai `websocat` sebelum bikin mobile app.

2. **Jangan implement semua sekaligus**: Mulai tanpa auth (skip crypto), tanpa BLE, tanpa mDNS. Tambahkan satu per satu.

3. **portable-pty perlu spawn_blocking**: Karena portable-pty synchronous, wrap read operations dalam `tokio::task::spawn_blocking`.

4. **Test permission detection**: Jalankan Claude Code manual, catat exact output format permission prompt, lalu buat regex yang cocok.

5. **Gunakan tracing**: Semua log harus pakai `tracing` crate dengan level yang tepat (info, debug, warn, error).

6. **Error handling**: Gunakan `anyhow` untuk application errors, `thiserror` untuk library errors di core.

7. **Jangan hardcode paths**: Gunakan `dirs` crate untuk resolve home directory. Config di `~/.codebridge/`.

8. **Cargo workspace**: Pastikan semua shared dependencies ada di workspace level untuk consistency.
