# Codeck

Remote controller for [Claude Code](https://docs.anthropic.com/en/docs/claude-code). Send prompts from a mobile device over WebSocket, stream output in real-time, and approve/reject permission requests — all without sitting at your computer.

## Prerequisites

- **Rust** toolchain (1.75+) — install via [rustup](https://rustup.rs/)
- **Claude Code CLI** installed and available in `PATH`

## Project Structure

```
codeck/
├── Cargo.toml                  # Workspace manifest
└── crates/
    ├── codeck-core/            # Shared library (protocol types, config)
    └── codeck-daemon/          # Relay daemon binary
```

- **codeck-core** — Message protocol definitions (`protocol.rs`), configuration loading/saving (`config.rs`), and shared types used by both daemon and future mobile FFI.
- **codeck-daemon** — Background service that listens for WebSocket connections, spawns Claude Code in a PTY, streams output to connected clients, detects and relays permission prompts, and persists session history to SQLite.

### Daemon Modules

| Module | Description |
|--------|-------------|
| `server.rs` | WebSocket server, client lifecycle, message dispatch |
| `pty_manager.rs` | Spawn Claude Code in a PTY, stream output, handle permissions |
| `permission.rs` | Regex-based permission prompt detection, risk classification, config-driven auto-approve |
| `storage.rs` | SQLite persistence for paired devices, sessions, and projects |
| `state.rs` | Shared application state (`AppState`) |

## Build

```bash
cargo build --workspace
```

For a release build:

```bash
cargo build --release -p codeck-daemon
```

The binary is output to `target/release/codeck-daemon` (or `codeck-daemon.exe` on Windows).

## Run

Start the daemon:

```bash
cargo run -p codeck-daemon -- serve
```

### CLI Flags

| Flag | Default | Description |
|------|---------|-------------|
| `--port`, `-p` | `7878` | WebSocket listen port |
| `--project` | none | Path to a project directory to register |

Example with options:

```bash
cargo run -p codeck-daemon -- serve --port 9090 --project /path/to/my/project
```

If no subcommand is given, `serve` is used by default:

```bash
cargo run -p codeck-daemon
```

## Configuration

On first run the daemon creates a config file at:

```
~/.codeck/config.toml
```

Key settings:

```toml
host = "0.0.0.0"                  # Bind address
port = 7878                        # WebSocket port
enable_ble = true                  # BLE support (not yet implemented)
enable_mdns = true                 # mDNS broadcast (not yet implemented)
permission_timeout_secs = 300      # Seconds to wait before auto-rejecting a permission
project_paths = []                 # Registered project directories
db_path = "~/.codeck/codeck.db"    # SQLite database path
```

### Auto-Approve Rules

You can define rules that automatically approve or deny permission requests based on glob patterns and risk level ceilings:

```toml
[[auto_approve_rules]]
pattern = "**/*.rs"        # Glob pattern matched against the file/command detail
action = "Allow"           # "Allow" or "Deny"
risk_level_max = "Medium"  # Maximum risk level: Low, Medium, High, Critical
```

Rules are evaluated in order — the first matching rule wins. Requests that exceed the rule's `risk_level_max` are skipped (fall through to the next rule). If no rule matches, the permission is forwarded to the connected mobile client.

## Storage

The daemon persists data in an SQLite database (default `~/.codeck/codeck.db`). The database is created automatically on first run with WAL mode enabled.

**Tables:**

| Table | Purpose |
|-------|---------|
| `paired_devices` | Registered mobile devices (id, name, public key, JWT secret) |
| `sessions` | Prompt execution history (prompt, output, files changed, duration) |
| `projects` | Known project directories with last-used timestamps |

Session history and project listings are queryable from connected clients via `GetHistory` and `ListProjects` messages.

## Testing with websocat

Install [websocat](https://github.com/vi/websocat) and connect to the running daemon:

```bash
websocat ws://127.0.0.1:7878
```

On connect you will receive a `StatusUpdate` message. Below are example JSON messages you can send.

**Ping:**

```json
{"type":"Ping","payload":{"timestamp":1700000000000}}
```

**Send a prompt:**

```json
{"type":"SendPrompt","payload":{"id":"550e8400-e29b-41d4-a716-446655440000","prompt":"hello world","project_path":null,"context_files":[],"auto_approve":false}}
```

Output chunks stream back as `OutputChunk` messages. When Claude Code asks for permission, the daemon sends a `PermissionRequest`. Respond with:

**Approve a permission:**

```json
{"type":"PermissionResponse","payload":{"request_id":"<id-from-request>","approved":true}}
```

**Cancel execution:**

```json
{"type":"CancelExecution"}
```

**List projects:**

```json
{"type":"ListProjects"}
```

**Get session history:**

```json
{"type":"GetHistory","payload":{"limit":10}}
```

**Switch active project:**

```json
{"type":"SwitchProject","payload":{"path":"/path/to/project"}}
```

## Permission Detection

The daemon automatically detects Claude Code permission prompts in terminal output using regex patterns. Supported formats include:

- `Allow Bash: npm install?` — extracts command, classified as High risk
- `Allow Edit: src/main.rs?` — extracts file path, classified as Medium risk
- `Allow Read tool?` — tool-level approval, classified as Low risk
- Generic `(y/n)` prompts

When a prompt is detected the daemon first checks auto-approve rules from config. If no rule matches, a `PermissionRequest` is broadcast to all connected clients. If no response arrives within `permission_timeout_secs`, the request is auto-rejected.

## Run Tests

```bash
cargo test --workspace
```

The test suite covers protocol serialization, permission detection (including Claude Code-specific patterns), auto-approve rule matching, SQLite CRUD operations, and path resolution.

## Logging

The daemon uses the `RUST_LOG` environment variable for log verbosity (via `tracing-subscriber`):

```bash
RUST_LOG=codeck_daemon=debug cargo run -p codeck-daemon -- serve
```

Common levels: `error`, `warn`, `info`, `debug`, `trace`.

## License

MIT
