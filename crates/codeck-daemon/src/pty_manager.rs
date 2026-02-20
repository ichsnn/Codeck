use crate::permission;
use crate::state::AppState;
use anyhow::{Context, Result};
use chrono::Utc;
use codeck_core::protocol::{
    ChunkType, ExecutionSummary, OutputChunk, PermissionRequest, PromptRequest, ServerMessage,
};
use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};
use std::io::{Read, Write};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

pub struct PtyManager {
    state: Arc<AppState>,
}

impl PtyManager {
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }

    /// Execute a prompt by spawning Claude Code in a PTY
    pub async fn execute_prompt(
        &self,
        request: PromptRequest,
        mut cancel_rx: oneshot::Receiver<()>,
    ) -> Result<ExecutionSummary> {
        let session_id = request.id;
        let prompt = request.prompt.clone();
        let start = std::time::Instant::now();

        // Determine working directory
        let working_dir = request
            .project_path
            .clone()
            .or_else(|| {
                let proj = self.state.active_project.blocking_read();
                proj.clone()
            })
            .unwrap_or_else(|| ".".to_string());

        tracing::info!(
            session_id = %session_id,
            prompt = %prompt,
            working_dir = %working_dir,
            "spawning claude"
        );

        // Spawn Claude in a PTY
        let pty_system = NativePtySystem::default();
        let pair = pty_system
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to open pty")?;

        let mut cmd = CommandBuilder::new("claude");
        cmd.arg("--no-input");
        cmd.arg(&prompt);
        cmd.cwd(&working_dir);

        let _child = pair
            .slave
            .spawn_command(cmd)
            .context("failed to spawn claude - is it installed and in PATH?")?;

        // Drop slave since we don't need it after spawning
        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .context("failed to clone pty reader")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to take pty writer")?;

        // Channel for output from the blocking read loop
        let (output_tx, mut output_rx) = mpsc::channel::<String>(256);

        // Spawn blocking reader task
        let reader_handle = tokio::task::spawn_blocking(move || {
            read_pty_output(reader, output_tx);
        });

        // Process output asynchronously
        let state = self.state.clone();
        let mut output_buffer = String::new();
        let mut line_buffer = String::new();
        let pty_writer = Arc::new(tokio::sync::Mutex::new(writer));

        loop {
            tokio::select! {
                // Check for cancellation
                _ = &mut cancel_rx => {
                    tracing::info!(session_id = %session_id, "execution cancelled");
                    drop(pty_writer);
                    // The child process will be killed when master is dropped
                    drop(pair.master);
                    let _ = reader_handle.await;

                    return Ok(ExecutionSummary {
                        session_id,
                        prompt,
                        files_changed: vec![],
                        duration_ms: start.elapsed().as_millis() as u64,
                        success: false,
                        summary: "Cancelled by user".to_string(),
                    });
                }

                // Receive output chunks
                chunk = output_rx.recv() => {
                    match chunk {
                        Some(text) => {
                            output_buffer.push_str(&text);
                            line_buffer.push_str(&text);

                            // Send output chunk to clients
                            let msg = ServerMessage::OutputChunk(OutputChunk {
                                session_id,
                                content: text.clone(),
                                chunk_type: ChunkType::Stdout,
                                timestamp: Utc::now(),
                            });
                            state.broadcast(&msg).await;

                            // Check for permission prompts in the accumulated line buffer
                            // Process complete lines
                            while let Some(newline_pos) = line_buffer.find('\n') {
                                let line = line_buffer[..newline_pos].to_string();
                                line_buffer = line_buffer[newline_pos + 1..].to_string();

                                if let Some(perm_info) = permission::detect_permission(&line) {
                                    let request_id = Uuid::new_v4();

                                    tracing::info!(
                                        request_id = %request_id,
                                        action = %perm_info.action,
                                        detail = %perm_info.detail,
                                        "permission prompt detected"
                                    );

                                    // Create oneshot channel for the response
                                    let (perm_tx, perm_rx) = oneshot::channel::<bool>();
                                    {
                                        let mut pending = state.pending_permissions.write().await;
                                        pending.insert(
                                            request_id,
                                            crate::state::PendingPermission { tx: perm_tx },
                                        );
                                    }

                                    // Broadcast permission request
                                    let perm_msg = ServerMessage::PermissionRequest(PermissionRequest {
                                        id: request_id,
                                        session_id,
                                        action: perm_info.action,
                                        detail: perm_info.detail,
                                        risk_level: perm_info.risk_level,
                                        timestamp: Utc::now(),
                                    });
                                    state.broadcast(&perm_msg).await;

                                    // Wait for response with timeout
                                    let timeout_secs = state.config.permission_timeout_secs;
                                    let writer_clone = pty_writer.clone();

                                    let approved = tokio::select! {
                                        result = perm_rx => {
                                            result.unwrap_or(false)
                                        }
                                        _ = tokio::time::sleep(
                                            std::time::Duration::from_secs(timeout_secs)
                                        ) => {
                                            tracing::warn!(
                                                request_id = %request_id,
                                                "permission timeout, auto-rejecting"
                                            );
                                            false
                                        }
                                    };

                                    // Clean up pending permission
                                    {
                                        let mut pending = state.pending_permissions.write().await;
                                        pending.remove(&request_id);
                                    }

                                    // Write response to PTY
                                    let response = if approved { "y\n" } else { "n\n" };
                                    let mut w = writer_clone.lock().await;
                                    if let Err(e) = w.write_all(response.as_bytes()) {
                                        tracing::error!("failed to write permission response: {e}");
                                    }
                                    let _ = w.flush();
                                }
                            }

                            // Also check the remaining line buffer (might have prompt without newline)
                            if !line_buffer.is_empty() {
                                if let Some(perm_info) = permission::detect_permission(&line_buffer) {
                                    let request_id = Uuid::new_v4();

                                    tracing::info!(
                                        request_id = %request_id,
                                        action = %perm_info.action,
                                        "permission prompt detected (partial line)"
                                    );

                                    let (perm_tx, perm_rx) = oneshot::channel::<bool>();
                                    {
                                        let mut pending = state.pending_permissions.write().await;
                                        pending.insert(
                                            request_id,
                                            crate::state::PendingPermission { tx: perm_tx },
                                        );
                                    }

                                    let perm_msg = ServerMessage::PermissionRequest(PermissionRequest {
                                        id: request_id,
                                        session_id,
                                        action: perm_info.action,
                                        detail: perm_info.detail,
                                        risk_level: perm_info.risk_level,
                                        timestamp: Utc::now(),
                                    });
                                    state.broadcast(&perm_msg).await;

                                    let timeout_secs = state.config.permission_timeout_secs;
                                    let writer_clone = pty_writer.clone();

                                    let approved = tokio::select! {
                                        result = perm_rx => {
                                            result.unwrap_or(false)
                                        }
                                        _ = tokio::time::sleep(
                                            std::time::Duration::from_secs(timeout_secs)
                                        ) => {
                                            tracing::warn!(
                                                request_id = %request_id,
                                                "permission timeout, auto-rejecting"
                                            );
                                            false
                                        }
                                    };

                                    {
                                        let mut pending = state.pending_permissions.write().await;
                                        pending.remove(&request_id);
                                    }

                                    let response = if approved { "y\n" } else { "n\n" };
                                    let mut w = writer_clone.lock().await;
                                    if let Err(e) = w.write_all(response.as_bytes()) {
                                        tracing::error!("failed to write permission response: {e}");
                                    }
                                    let _ = w.flush();

                                    line_buffer.clear();
                                }
                            }
                        }
                        None => {
                            // Reader finished (process exited)
                            break;
                        }
                    }
                }
            }
        }

        // Wait for reader task to finish
        let _ = reader_handle.await;

        // Wait briefly for child to fully exit
        drop(pair.master);

        let duration_ms = start.elapsed().as_millis() as u64;
        tracing::info!(
            session_id = %session_id,
            duration_ms = duration_ms,
            "execution complete"
        );

        let summary = ExecutionSummary {
            session_id,
            prompt,
            files_changed: vec![],
            duration_ms,
            success: true,
            summary: format!(
                "Completed in {:.1}s",
                duration_ms as f64 / 1000.0
            ),
        };

        // Broadcast completion
        let msg = ServerMessage::ExecutionComplete(summary.clone());
        self.state.broadcast(&msg).await;

        Ok(summary)
    }
}

/// Blocking function that reads from PTY and sends output through channel.
/// Runs inside `spawn_blocking`.
fn read_pty_output(mut reader: Box<dyn Read + Send>, tx: mpsc::Sender<String>) {
    let mut buf = [0u8; 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break, // EOF
            Ok(n) => {
                let raw = &buf[..n];
                // Strip ANSI escape codes
                let stripped = strip_ansi_escapes::strip(raw);
                let text = String::from_utf8_lossy(&stripped).to_string();
                if tx.blocking_send(text).is_err() {
                    break; // Receiver dropped
                }
            }
            Err(e) => {
                tracing::debug!("pty read error (process likely exited): {e}");
                break;
            }
        }
    }
}
