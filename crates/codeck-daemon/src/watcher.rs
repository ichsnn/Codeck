use anyhow::{Context, Result};
use codeck_core::protocol::{ChangeType, FileChange};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Maximum file size to include in snapshots (1 MB).
const MAX_FILE_SIZE: u64 = 1_048_576;

/// Directories to skip when walking the project tree.
const IGNORE_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".DS_Store",
    "__pycache__",
    ".venv",
    "dist",
    "build",
];

/// A mapping from relative file paths to their text content.
pub type FileSnapshot = HashMap<PathBuf, String>;

// ── Snapshot ─────────────────────────────────────────────────────

/// Recursively read all text files under `project_path` into a snapshot.
///
/// Files are stored with **relative** paths (e.g. `src/main.rs`).
/// Skips ignored directories, symlinks, binary files, and files larger
/// than [`MAX_FILE_SIZE`].
pub fn snapshot_directory(project_path: &Path) -> Result<FileSnapshot> {
    let mut snapshot = FileSnapshot::new();
    walk_directory(project_path, project_path, &mut snapshot)?;
    Ok(snapshot)
}

fn walk_directory(base: &Path, current: &Path, snapshot: &mut FileSnapshot) -> Result<()> {
    let entries = match std::fs::read_dir(current) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::debug!("skipping unreadable dir {}: {e}", current.display());
            return Ok(());
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };

        let path = entry.path();

        // Skip symlinks
        if path.symlink_metadata().map(|m| m.is_symlink()).unwrap_or(false) {
            continue;
        }

        if path.is_dir() {
            if should_ignore_path(&path) {
                continue;
            }
            walk_directory(base, &path, snapshot)?;
        } else if path.is_file() {
            // Skip files that are too large
            let metadata = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if metadata.len() > MAX_FILE_SIZE {
                continue;
            }

            // Try to read as UTF-8 text; skip binary files
            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    let rel = path
                        .strip_prefix(base)
                        .unwrap_or(&path)
                        .to_path_buf();
                    snapshot.insert(rel, content);
                }
                Err(_) => {
                    // Binary or unreadable — skip
                }
            }
        }
    }

    Ok(())
}

/// Returns `true` if any component of `path` matches an ignored directory name.
fn should_ignore_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| IGNORE_DIRS.contains(&name))
        .unwrap_or(false)
}

// ── Diff computation ─────────────────────────────────────────────

/// Compare two snapshots and return a list of file changes.
///
/// - Files in `pre` but not `post` → Deleted
/// - Files in `post` but not `pre` → Created
/// - Files in both with different content → Modified (includes unified diff)
///
/// Results are sorted by path for deterministic output.
pub fn compute_changes(pre: &FileSnapshot, post: &FileSnapshot) -> Vec<FileChange> {
    let mut changes = Vec::new();

    // Deleted or Modified
    for (path, old_content) in pre {
        match post.get(path) {
            None => {
                changes.push(FileChange {
                    path: path.to_string_lossy().to_string(),
                    change_type: ChangeType::Deleted,
                    diff: None,
                    lines_added: 0,
                    lines_removed: old_content.lines().count() as u32,
                });
            }
            Some(new_content) if new_content != old_content => {
                let diff = compute_diff(old_content, new_content);
                let (added, removed) = count_diff_lines(&diff);
                changes.push(FileChange {
                    path: path.to_string_lossy().to_string(),
                    change_type: ChangeType::Modified,
                    diff: Some(diff),
                    lines_added: added,
                    lines_removed: removed,
                });
            }
            _ => {} // Unchanged
        }
    }

    // Created
    for (path, new_content) in post {
        if !pre.contains_key(path) {
            changes.push(FileChange {
                path: path.to_string_lossy().to_string(),
                change_type: ChangeType::Created,
                diff: None,
                lines_added: new_content.lines().count() as u32,
                lines_removed: 0,
            });
        }
    }

    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

/// Produce a unified diff between `old` and `new` with 3 lines of context.
pub fn compute_diff(old: &str, new: &str) -> String {
    similar::TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .to_string()
}

/// Count added (`+`) and removed (`-`) lines in a unified diff string.
///
/// Header lines (`+++` / `---`) are excluded from the count.
pub fn count_diff_lines(diff: &str) -> (u32, u32) {
    let mut added: u32 = 0;
    let mut removed: u32 = 0;

    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }

    (added, removed)
}

// ── Git-based diff ───────────────────────────────────────────────

/// Use `git2` to obtain the list of unstaged changes in `project_path`.
///
/// This is a complement to the snapshot approach and can be used when
/// a git repository is available.
pub fn get_git_changes(project_path: &Path) -> Result<Vec<FileChange>> {
    let repo = git2::Repository::open(project_path)
        .with_context(|| format!("not a git repo: {}", project_path.display()))?;

    let diff = repo
        .diff_index_to_workdir(None, None)
        .context("failed to diff index to workdir")?;

    let mut changes = Vec::new();

    diff.foreach(
        &mut |delta, _progress| {
            let change_type = match delta.status() {
                git2::Delta::Added | git2::Delta::Untracked => ChangeType::Created,
                git2::Delta::Deleted => ChangeType::Deleted,
                git2::Delta::Modified => ChangeType::Modified,
                git2::Delta::Renamed => {
                    let from = delta
                        .old_file()
                        .path()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    ChangeType::Renamed { from }
                }
                _ => return true, // skip others
            };

            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();

            changes.push(FileChange {
                path,
                change_type,
                diff: None,
                lines_added: 0,
                lines_removed: 0,
            });

            true
        },
        None,
        None,
        None,
    )?;

    changes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(changes)
}

// ── Real-time watcher ────────────────────────────────────────────

/// Start a real-time file watcher on `project_path`.
///
/// File change batches are sent through `tx` after a 500 ms debounce window.
/// The returned [`notify::RecommendedWatcher`] must be kept alive by the
/// caller; dropping it stops the watcher.
pub fn start_watcher(
    project_path: PathBuf,
    tx: tokio::sync::mpsc::Sender<Vec<FileChange>>,
) -> Result<notify::RecommendedWatcher> {
    use notify::{RecursiveMode, Watcher};

    let (notify_tx, notify_rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();

    let mut watcher = notify::recommended_watcher(notify_tx)?;
    watcher.watch(&project_path, RecursiveMode::Recursive)?;

    // Spawn a background task that debounces events
    let base = project_path.clone();
    tokio::task::spawn(async move {
        debounce_loop(notify_rx, tx, base).await;
    });

    Ok(watcher)
}

async fn debounce_loop(
    notify_rx: std::sync::mpsc::Receiver<notify::Result<notify::Event>>,
    tx: tokio::sync::mpsc::Sender<Vec<FileChange>>,
    base: PathBuf,
) {
    let mut pending: HashSet<PathBuf> = HashSet::new();
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));

    loop {
        tokio::select! {
            _ = interval.tick() => {
                if pending.is_empty() {
                    continue;
                }
                let batch: Vec<FileChange> = pending.drain().filter_map(|path| {
                    let rel = path.strip_prefix(&base).unwrap_or(&path);
                    if should_ignore_path(&path) {
                        return None;
                    }
                    let change_type = if !path.exists() {
                        ChangeType::Deleted
                    } else if path.is_file() {
                        ChangeType::Modified // simplified — we don't track Created vs Modified in live mode
                    } else {
                        return None;
                    };
                    Some(FileChange {
                        path: rel.to_string_lossy().to_string(),
                        change_type,
                        diff: None,
                        lines_added: 0,
                        lines_removed: 0,
                    })
                }).collect();

                if !batch.is_empty() {
                    if tx.send(batch).await.is_err() {
                        break; // receiver dropped
                    }
                }
            }
            // Poll the synchronous channel in a non-blocking fashion
            _ = tokio::task::yield_now() => {
                while let Ok(event) = notify_rx.try_recv() {
                    if let Ok(event) = event {
                        for path in event.paths {
                            pending.insert(path);
                        }
                    }
                }
            }
        }
    }
}

// ── Tests ────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_reads_text_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir(&src).unwrap();
        std::fs::write(src.join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.path().join("README.md"), "# Hello").unwrap();

        let snap = snapshot_directory(dir.path()).unwrap();
        assert_eq!(snap.len(), 2);
        assert_eq!(snap[&PathBuf::from("src/main.rs")], "fn main() {}");
        assert_eq!(snap[&PathBuf::from("README.md")], "# Hello");
    }

    #[test]
    fn snapshot_skips_ignored_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let git_dir = dir.path().join(".git");
        std::fs::create_dir(&git_dir).unwrap();
        std::fs::write(git_dir.join("config"), "secret").unwrap();

        let node_dir = dir.path().join("node_modules");
        std::fs::create_dir(&node_dir).unwrap();
        std::fs::write(node_dir.join("pkg.js"), "code").unwrap();

        std::fs::write(dir.path().join("app.rs"), "hello").unwrap();

        let snap = snapshot_directory(dir.path()).unwrap();
        assert_eq!(snap.len(), 1);
        assert!(snap.contains_key(&PathBuf::from("app.rs")));
    }

    #[test]
    fn snapshot_skips_large_files() {
        let dir = tempfile::tempdir().unwrap();
        // Create a file larger than MAX_FILE_SIZE (1 MB)
        let large = vec![b'x'; (MAX_FILE_SIZE + 1) as usize];
        std::fs::write(dir.path().join("big.bin"), &large).unwrap();
        std::fs::write(dir.path().join("small.txt"), "ok").unwrap();

        let snap = snapshot_directory(dir.path()).unwrap();
        assert_eq!(snap.len(), 1);
        assert!(snap.contains_key(&PathBuf::from("small.txt")));
    }

    #[test]
    fn snapshot_skips_binary_files() {
        let dir = tempfile::tempdir().unwrap();
        // Invalid UTF-8
        std::fs::write(dir.path().join("binary.dat"), &[0xFF, 0xFE, 0x00, 0x01]).unwrap();
        std::fs::write(dir.path().join("text.txt"), "hello").unwrap();

        let snap = snapshot_directory(dir.path()).unwrap();
        assert_eq!(snap.len(), 1);
        assert!(snap.contains_key(&PathBuf::from("text.txt")));
    }

    #[test]
    fn compute_changes_modified() {
        let mut pre = FileSnapshot::new();
        pre.insert(PathBuf::from("a.txt"), "old content".into());

        let mut post = FileSnapshot::new();
        post.insert(PathBuf::from("a.txt"), "new content".into());

        let changes = compute_changes(&pre, &post);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "a.txt");
        assert!(matches!(changes[0].change_type, ChangeType::Modified));
        assert!(changes[0].diff.is_some());
    }

    #[test]
    fn compute_changes_created() {
        let pre = FileSnapshot::new();
        let mut post = FileSnapshot::new();
        post.insert(PathBuf::from("new.txt"), "hello\nworld\n".into());

        let changes = compute_changes(&pre, &post);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "new.txt");
        assert!(matches!(changes[0].change_type, ChangeType::Created));
        assert_eq!(changes[0].lines_added, 2);
    }

    #[test]
    fn compute_changes_deleted() {
        let mut pre = FileSnapshot::new();
        pre.insert(PathBuf::from("gone.txt"), "bye\n".into());

        let post = FileSnapshot::new();

        let changes = compute_changes(&pre, &post);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "gone.txt");
        assert!(matches!(changes[0].change_type, ChangeType::Deleted));
        assert_eq!(changes[0].lines_removed, 1);
    }

    #[test]
    fn compute_changes_unchanged() {
        let mut pre = FileSnapshot::new();
        pre.insert(PathBuf::from("same.txt"), "content".into());

        let mut post = FileSnapshot::new();
        post.insert(PathBuf::from("same.txt"), "content".into());

        let changes = compute_changes(&pre, &post);
        assert!(changes.is_empty());
    }

    #[test]
    fn compute_diff_unified_format() {
        let old = "line1\nline2\nline3\n";
        let new = "line1\nmodified\nline3\n";
        let diff = compute_diff(old, new);
        assert!(diff.contains("-line2"));
        assert!(diff.contains("+modified"));
    }

    #[test]
    fn count_diff_lines_correct() {
        let diff = "--- a\n+++ b\n@@ -1,3 +1,3 @@\n line1\n-line2\n+modified\n line3\n";
        let (added, removed) = count_diff_lines(diff);
        assert_eq!(added, 1);
        assert_eq!(removed, 1);
    }

    #[test]
    fn changes_sorted_by_path() {
        let mut pre = FileSnapshot::new();
        pre.insert(PathBuf::from("z.txt"), "a".into());
        pre.insert(PathBuf::from("a.txt"), "b".into());

        let post = FileSnapshot::new(); // both deleted

        let changes = compute_changes(&pre, &post);
        assert_eq!(changes[0].path, "a.txt");
        assert_eq!(changes[1].path, "z.txt");
    }
}
