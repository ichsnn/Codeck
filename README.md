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
    └── codeck-daemon/          # Relay daemon binary (WebSocket server + PTY manager)
```

- **codeck-core** — Message protocol definitions, configuration loading/saving, shared types used by both daemon and future mobile FFI.
- **codeck-daemon** — Background service that listens for WebSocket connections, spawns Claude Code in a PTY, streams output to connected clients, and relays permission prompts.

## Build

```bash
cargo build --workspace
```

For a release build:

```bash
cargo build --release -p codeck-daemon
```

The binary is output to `target/release/codeck` (or `codeck.exe` on Windows).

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
db_path = "~/.codeck/codeck.db"    # SQLite database path (not yet used)
```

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

## Run Tests

```bash
cargo test --workspace
```

## Logging

The daemon uses the `RUST_LOG` environment variable for log verbosity (via `tracing-subscriber`):

```bash
RUST_LOG=codeck_daemon=debug cargo run -p codeck-daemon -- serve
```

Common levels: `error`, `warn`, `info`, `debug`, `trace`.

## License

MIT
