# Codeck

Remote controller for [Claude Code](https://docs.anthropic.com/en/docs/claude-code). Send prompts from a mobile device over WebSocket, stream output in real-time, and approve/reject permission requests — all without sitting at your computer.

## Prerequisites

- **Rust** toolchain (1.75+) — install via [rustup](https://rustup.rs/)
- **Claude Code CLI** installed and available in `PATH`

## Project Structure

```
codeck/
├── Cargo.toml                  # Workspace manifest
├── crates/
│   ├── codeck-core/            # Shared library (protocol types, config)
│   └── codeck-daemon/          # Relay daemon (library + binary)
│       ├── src/
│       └── tests/              # Integration tests
└── scripts/
    └── test_with_websocat.sh   # Manual testing script
```

- **codeck-core** — Message protocol definitions (`protocol.rs`), configuration loading/saving (`config.rs`), cryptography primitives (`crypto.rs`), and shared types used by both daemon and future mobile FFI.
- **codeck-daemon** — Background service that listens for WebSocket connections, authenticates clients via TOTP pairing + JWT, spawns Claude Code in a PTY, streams output to connected clients, detects and relays permission prompts, broadcasts itself via mDNS, and persists session history to SQLite. Exposes a library (`codeck_daemon`) for integration testing alongside the `codeck-daemon` binary.

### Daemon Modules

| Module | Description |
|--------|-------------|
| `server.rs` | WebSocket server, two-phase auth gate (TOTP pairing / JWT auth), client lifecycle, message dispatch |
| `pty_manager.rs` | Spawn Claude Code in a PTY, stream output, handle permissions |
| `permission.rs` | Regex-based permission prompt detection, risk classification, config-driven auto-approve |
| `session.rs` | Session lifecycle — pre/post file snapshots and execution summary builder |
| `watcher.rs` | File snapshot, unified diff computation (`similar`), git-based diff (`git2`), real-time file watching (`notify`) |
| `discovery.rs` | mDNS service broadcasting (`_codeck._tcp.local.`) for LAN auto-discovery |
| `storage.rs` | SQLite persistence for paired devices, sessions, and projects |
| `state.rs` | Shared application state (`AppState`) with cancellation token for graceful shutdown |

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

### CLI Commands

| Command | Description |
|---------|-------------|
| `serve` | Start the daemon (default if no command given) |
| `pair` | Show a 6-digit pairing code for the mobile app |
| `status` | Check whether the daemon is running |
| `config list\|get\|set` | View or modify configuration |
| `projects list\|add\|remove` | Manage registered project directories |

### Serve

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

The daemon prints a colored banner on startup and shuts down gracefully on Ctrl+C — active PTY processes are killed, the server stops accepting connections, and all client channels are closed before exiting.

### Pairing

Generate a 6-digit TOTP code to pair a mobile device:

```bash
cargo run -p codeck-daemon -- pair --once
# or equivalently:
cargo run -p codeck-daemon -- pair --show-code
```

Without `--once`, the code refreshes every 30 seconds until you press Ctrl+C. The mobile app enters this code to establish a trusted connection and receives a JWT token for future authentication.

### Status

Check if the daemon is currently running:

```bash
cargo run -p codeck-daemon -- status
```

This probes the configured port on localhost and reports whether the daemon is reachable.

### Config

View and modify `~/.codeck/config.toml` from the command line:

```bash
# Show all settings
cargo run -p codeck-daemon -- config list

# Get a single value
cargo run -p codeck-daemon -- config get port

# Set a value (type is inferred from the existing field)
cargo run -p codeck-daemon -- config set port 9090
cargo run -p codeck-daemon -- config set enable_mdns false
```

### Projects

Manage the list of registered project directories:

```bash
# List registered projects
cargo run -p codeck-daemon -- projects list

# Add a project (path is canonicalized to absolute)
cargo run -p codeck-daemon -- projects add .

# Remove a project
cargo run -p codeck-daemon -- projects remove /absolute/path/to/project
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
enable_mdns = true                 # mDNS LAN discovery broadcast
permission_timeout_secs = 300      # Seconds to wait before auto-rejecting a permission
project_paths = []                 # Registered project directories
db_path = "~/.codeck/codeck.db"    # SQLite database path
# totp_secret = "..."              # Auto-generated on first run; used for pairing codes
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

## File Change Detection

When a prompt is executed the daemon automatically tracks which files were changed:

1. **Pre-snapshot** — Before spawning Claude Code, all text files in the project directory are read into memory (skipping `.git/`, `node_modules/`, `target/`, binary files, and files >1 MB).
2. **Post-diff** — After Claude Code exits, a second snapshot is taken and compared against the first using `similar` to produce unified diffs.
3. **Summary** — The resulting `ExecutionComplete` message includes a `files_changed` array with per-file change type (Created / Modified / Deleted), unified diff, and line counts.

The session is persisted to SQLite with the full `FileChange` data (backward-compatible with older `Vec<String>` records).

A git-based diff helper (`get_git_changes`) and a real-time file watcher (`start_watcher` with 500 ms debounce) are also available for future use.

## WebSocket Protocol

Connect to the running daemon with any WebSocket client (e.g. `websocat ws://127.0.0.1:7878`).

Connections must authenticate within 30 seconds. Unauthenticated messages receive an `AUTH_REQUIRED` error and the connection is closed.

**Pair a new device** (get the code from `codeck-daemon pair --once`):

```json
{"type":"PairRequest","payload":{"code":"123456","device_name":"my-phone"}}
```

On success you receive a `PairResult` with a JWT token. Save this token for future connections.

**Authenticate with an existing token:**

```json
{"type":"Authenticate","payload":{"token":"eyJ..."}}
```

On success you receive `AuthResult{success:true}` followed by a `StatusUpdate`. You can now send all other messages.

### Messages (after auth)

| Message | Example |
|---------|---------|
| Ping | `{"type":"Ping","payload":{"timestamp":1700000000000}}` |
| SendPrompt | `{"type":"SendPrompt","payload":{"id":"550e8400-...","prompt":"hello world","project_path":null,"context_files":[],"auto_approve":false}}` |
| PermissionResponse | `{"type":"PermissionResponse","payload":{"request_id":"<id>","approved":true}}` |
| CancelExecution | `{"type":"CancelExecution"}` |
| ListProjects | `{"type":"ListProjects"}` |
| GetHistory | `{"type":"GetHistory","payload":{"limit":10}}` |
| SwitchProject | `{"type":"SwitchProject","payload":{"path":"/path/to/project"}}` |

## Permission Detection

The daemon automatically detects Claude Code permission prompts in terminal output using regex patterns. Supported formats include:

- `Allow Bash: npm install?` — extracts command, classified as High risk
- `Allow Edit: src/main.rs?` — extracts file path, classified as Medium risk
- `Allow Read tool?` — tool-level approval, classified as Low risk
- Generic `(y/n)` prompts

When a prompt is detected the daemon first checks auto-approve rules from config. If no rule matches, a `PermissionRequest` is broadcast to all connected clients. If no response arrives within `permission_timeout_secs`, the request is auto-rejected.

## Testing

### Run All Tests

```bash
cargo test --workspace
```

### Unit Tests (51 tests)

The unit test suite covers cryptography (X25519 key exchange, TOTP generation/verification, JWT roundtrip), protocol serialization, permission detection (including Claude Code-specific patterns), auto-approve rule matching, file snapshot/diff computation, session summary building, SQLite CRUD operations, and path resolution.

### Integration Tests (12 tests + 2 ignored)

End-to-end tests that start a real WebSocket server, connect as a client, authenticate, and exercise the full message flow:

```bash
# Run only integration tests
cargo test -p codeck-daemon --test integration_test

# Run ignored tests (test_auth_timeout needs 30s, test_prompt_execution needs claude CLI)
cargo test -p codeck-daemon --test integration_test -- --ignored
```

| Test | Verifies |
|------|----------|
| `test_unauthenticated_message_rejected` | Ping before auth returns `AUTH_REQUIRED`, connection closes |
| `test_pair_valid_totp` | Correct TOTP code produces `PairResult` with JWT token |
| `test_pair_invalid_totp` | Bad TOTP code produces failure, connection closes |
| `test_authenticate_with_valid_jwt` | Pair, disconnect, reconnect with saved token |
| `test_authenticate_with_invalid_jwt` | Garbage token is rejected |
| `test_authenticate_unknown_device` | Valid JWT format but device not in DB is rejected |
| `test_ping_pong` | Ping echoes timestamp, includes server time |
| `test_list_projects` | `ListProjects` returns a `ProjectList` |
| `test_get_history_empty` | Fresh DB returns empty session history |
| `test_already_authenticated_error` | Re-pairing after auth returns `ALREADY_AUTHENTICATED` |
| `test_cancel_when_not_running` | `CancelExecution` with no active run returns `NOT_RUNNING` |
| `test_multiple_clients` | Two clients pair and ping independently |

### Manual Testing with websocat

A test script is provided at `scripts/test_with_websocat.sh`. It requires [websocat](https://github.com/vi/websocat) and [jq](https://jqlang.github.io/jq/):

```bash
# Start the daemon in one terminal
cargo run -p codeck-daemon -- serve

# In another terminal, get the TOTP code and run the script
export TOTP_CODE=$(cargo run -p codeck-daemon -- pair --once 2>/dev/null | grep Code | awk '{print $NF}')
bash scripts/test_with_websocat.sh
```

The script tests pairing, unauthenticated rejection, JWT authentication, ping/pong, project listing, and history retrieval. It also prints instructions for interactive `SendPrompt` testing.

## Logging

The daemon uses the `RUST_LOG` environment variable for log verbosity (via `tracing-subscriber`):

```bash
RUST_LOG=codeck_daemon=debug cargo run -p codeck-daemon -- serve
```

Common levels: `error`, `warn`, `info`, `debug`, `trace`.

## License

MIT
