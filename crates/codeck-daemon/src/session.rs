use anyhow::Result;
use chrono::{DateTime, Utc};
use codeck_core::protocol::{ExecutionSummary, FileChange};
use std::path::PathBuf;
use uuid::Uuid;

use crate::watcher::{self, FileSnapshot};

/// Current state of a prompt execution session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    Running,
    WaitingPermission,
    Completed,
    Failed,
    Cancelled,
}

/// Tracks the lifecycle of a single prompt execution.
///
/// Holds the pre-execution file snapshot so that after Claude Code finishes
/// we can diff against the current filesystem state.
pub struct Session {
    pub id: Uuid,
    pub prompt: String,
    pub project_path: PathBuf,
    pub started_at: DateTime<Utc>,
    pub status: SessionStatus,
    pre_snapshot: Option<FileSnapshot>,
}

impl Session {
    pub fn new(id: Uuid, prompt: String, project_path: PathBuf) -> Self {
        Self {
            id,
            prompt,
            project_path,
            started_at: Utc::now(),
            status: SessionStatus::Running,
            pre_snapshot: None,
        }
    }

    /// Take a snapshot of all text files in the project directory.
    ///
    /// Should be called **before** spawning Claude Code so we have
    /// a baseline to diff against.
    pub fn take_pre_snapshot(&mut self) -> Result<()> {
        let snap = watcher::snapshot_directory(&self.project_path)?;
        tracing::debug!(
            session_id = %self.id,
            files = snap.len(),
            "pre-snapshot captured"
        );
        self.pre_snapshot = Some(snap);
        Ok(())
    }

    /// Store an externally-computed snapshot (used when snapshotting happens
    /// in a `spawn_blocking` context and the result is passed back).
    pub fn set_pre_snapshot(&mut self, snapshot: FileSnapshot) {
        self.pre_snapshot = Some(snapshot);
    }

    /// Take a post-execution snapshot and compute changes against the
    /// pre-execution snapshot.
    ///
    /// This **consumes** the pre-snapshot (via `.take()`) to avoid cloning
    /// the potentially large `HashMap`.
    pub fn compute_file_changes(mut self) -> Result<Vec<FileChange>> {
        let pre = match self.pre_snapshot.take() {
            Some(snap) => snap,
            None => {
                tracing::warn!(session_id = %self.id, "no pre-snapshot available, returning empty changes");
                return Ok(vec![]);
            }
        };

        let post = watcher::snapshot_directory(&self.project_path)?;
        Ok(watcher::compute_changes(&pre, &post))
    }

    pub fn set_status(&mut self, status: SessionStatus) {
        self.status = status;
    }

    /// Build an [`ExecutionSummary`] with a human-readable summary line.
    pub fn build_summary(
        session_id: Uuid,
        prompt: String,
        files_changed: Vec<FileChange>,
        duration_ms: u64,
        success: bool,
    ) -> ExecutionSummary {
        let summary = format_summary_text(&files_changed, duration_ms);
        ExecutionSummary {
            session_id,
            prompt,
            files_changed,
            duration_ms,
            success,
            summary,
        }
    }
}

/// Format the human-readable summary line for an execution.
fn format_summary_text(files_changed: &[FileChange], duration_ms: u64) -> String {
    let secs = duration_ms as f64 / 1000.0;
    if files_changed.is_empty() {
        format!("Completed in {secs:.1}s, no files changed")
    } else {
        let total_added: u32 = files_changed.iter().map(|f| f.lines_added).sum();
        let total_removed: u32 = files_changed.iter().map(|f| f.lines_removed).sum();
        format!(
            "Completed in {secs:.1}s, {} file(s) changed (+{} -{} lines)",
            files_changed.len(),
            total_added,
            total_removed,
        )
    }
}

// ── Tests ────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use codeck_core::protocol::ChangeType;

    #[test]
    fn build_summary_no_changes() {
        let summary =
            Session::build_summary(Uuid::new_v4(), "test".into(), vec![], 2500, true);
        assert_eq!(summary.summary, "Completed in 2.5s, no files changed");
        assert!(summary.success);
    }

    #[test]
    fn build_summary_with_changes() {
        let changes = vec![
            FileChange {
                path: "src/main.rs".into(),
                change_type: ChangeType::Modified,
                diff: None,
                lines_added: 10,
                lines_removed: 3,
            },
            FileChange {
                path: "README.md".into(),
                change_type: ChangeType::Created,
                diff: None,
                lines_added: 5,
                lines_removed: 0,
            },
        ];

        let summary =
            Session::build_summary(Uuid::new_v4(), "add feature".into(), changes, 4200, true);
        assert_eq!(
            summary.summary,
            "Completed in 4.2s, 2 file(s) changed (+15 -3 lines)"
        );
    }

    #[test]
    fn session_status_default_is_running() {
        let session = Session::new(Uuid::new_v4(), "test".into(), PathBuf::from("/tmp"));
        assert_eq!(session.status, SessionStatus::Running);
    }
}
