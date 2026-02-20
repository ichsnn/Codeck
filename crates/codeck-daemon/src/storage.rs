use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use codeck_core::protocol::{FileChange, ProjectInfo, SessionRecord};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Mutex;
use uuid::Uuid;

/// SQLite-backed persistence for paired devices, sessions, and projects.
///
/// Uses `std::sync::Mutex` (not tokio) because rusqlite is synchronous and
/// lock hold times are very short.
pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    /// Open (or create) the database at `db_path`.
    ///
    /// Tilde (`~/`) in the path is resolved to the user's home directory.
    /// Parent directories are created automatically.
    pub fn new(db_path: &str) -> Result<Self> {
        let path = resolve_path(db_path)?;

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create DB directory: {}", parent.display()))?;
        }

        let conn = Connection::open(&path)
            .with_context(|| format!("failed to open database: {}", path.display()))?;

        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.init_tables()?;
        Ok(storage)
    }

    /// Open an in-memory database (for tests).
    #[cfg(test)]
    fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.init_tables()?;
        Ok(storage)
    }

    fn init_tables(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();

        // Enable WAL mode for better concurrent read performance
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;

        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS paired_devices (
                id            TEXT PRIMARY KEY,
                device_name   TEXT NOT NULL,
                public_key    BLOB NOT NULL,
                jwt_secret    TEXT NOT NULL,
                paired_at     TEXT NOT NULL,
                last_seen_at  TEXT
            );

            CREATE TABLE IF NOT EXISTS sessions (
                id            TEXT PRIMARY KEY,
                project_path  TEXT NOT NULL,
                prompt        TEXT NOT NULL,
                output        TEXT,
                files_changed TEXT,
                success       INTEGER NOT NULL DEFAULT 0,
                duration_ms   INTEGER,
                created_at    TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS projects (
                path               TEXT PRIMARY KEY,
                name               TEXT NOT NULL,
                last_used_at       TEXT,
                auto_approve_rules TEXT
            );
            ",
        )?;

        Ok(())
    }

    // ── Paired devices ─────────────────────────────────────────────

    pub fn save_paired_device(
        &self,
        id: &str,
        device_name: &str,
        public_key: &[u8],
        jwt_secret: &str,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR REPLACE INTO paired_devices (id, device_name, public_key, jwt_secret, paired_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, device_name, public_key, jwt_secret, now],
        )?;
        Ok(())
    }

    pub fn get_paired_device(&self, device_id: &str) -> Result<Option<PairedDevice>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, device_name, public_key, jwt_secret, paired_at, last_seen_at
             FROM paired_devices WHERE id = ?1",
        )?;

        let mut rows = stmt.query(rusqlite::params![device_id])?;
        match rows.next()? {
            Some(row) => Ok(Some(PairedDevice {
                id: row.get(0)?,
                device_name: row.get(1)?,
                public_key: row.get(2)?,
                jwt_secret: row.get(3)?,
                paired_at: parse_datetime(row.get::<_, String>(4)?.as_str()),
                last_seen_at: row
                    .get::<_, Option<String>>(5)?
                    .as_deref()
                    .map(parse_datetime),
            })),
            None => Ok(None),
        }
    }

    pub fn update_device_last_seen(&self, device_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE paired_devices SET last_seen_at = ?1 WHERE id = ?2",
            rusqlite::params![now, device_id],
        )?;
        Ok(())
    }

    // ── Sessions ───────────────────────────────────────────────────

    pub fn save_session(
        &self,
        id: Uuid,
        project_path: &str,
        prompt: &str,
        output: Option<&str>,
        files_changed: &[FileChange],
        success: bool,
        duration_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        let files_json = serde_json::to_string(files_changed)?;

        conn.execute(
            "INSERT OR REPLACE INTO sessions (id, project_path, prompt, output, files_changed, success, duration_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                id.to_string(),
                project_path,
                prompt,
                output,
                files_json,
                success as i32,
                duration_ms as i64,
                now,
            ],
        )?;
        Ok(())
    }

    pub fn get_sessions(
        &self,
        project_path: Option<&str>,
        limit: u32,
    ) -> Result<Vec<SessionRecord>> {
        let conn = self.conn.lock().unwrap();

        let (sql, params): (&str, Vec<Box<dyn rusqlite::types::ToSql>>) = match project_path {
            Some(path) => (
                "SELECT id, prompt, created_at, files_changed, success
                 FROM sessions WHERE project_path = ?1
                 ORDER BY created_at DESC LIMIT ?2",
                vec![
                    Box::new(path.to_string()) as Box<dyn rusqlite::types::ToSql>,
                    Box::new(limit as i64),
                ],
            ),
            None => (
                "SELECT id, prompt, created_at, files_changed, success
                 FROM sessions ORDER BY created_at DESC LIMIT ?1",
                vec![Box::new(limit as i64) as Box<dyn rusqlite::types::ToSql>],
            ),
        };

        let mut stmt = conn.prepare(sql)?;
        let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        let rows = stmt.query_map(param_refs.as_slice(), |row| {
            let id_str: String = row.get(0)?;
            let prompt: String = row.get(1)?;
            let created_at: String = row.get(2)?;
            let files_json: Option<String> = row.get(3)?;
            let success: bool = row.get(4)?;

            let files_changed = files_json
                .map(|j| {
                    // Try new format (Vec<FileChange>) first
                    if let Ok(changes) = serde_json::from_str::<Vec<FileChange>>(&j) {
                        return changes.len() as u32;
                    }
                    // Fall back to old format (Vec<String>)
                    if let Ok(strings) = serde_json::from_str::<Vec<String>>(&j) {
                        return strings.len() as u32;
                    }
                    0
                })
                .unwrap_or(0);

            Ok(SessionRecord {
                id: Uuid::parse_str(&id_str).unwrap_or_else(|_| Uuid::new_v4()),
                prompt,
                timestamp: parse_datetime(&created_at),
                files_changed,
                success,
            })
        })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    // ── Projects ───────────────────────────────────────────────────

    pub fn save_project(&self, path: &str, name: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO projects (path, name) VALUES (?1, ?2)",
            rusqlite::params![path, name],
        )?;
        Ok(())
    }

    pub fn get_projects(&self) -> Result<Vec<ProjectInfo>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT path, name, last_used_at FROM projects ORDER BY last_used_at DESC NULLS LAST",
        )?;

        let rows = stmt.query_map([], |row| {
            let path: String = row.get(0)?;
            let name: String = row.get(1)?;
            let last_used: Option<String> = row.get(2)?;

            Ok(ProjectInfo {
                path,
                name,
                last_used: last_used.as_deref().map(parse_datetime),
                git_branch: None,
            })
        })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    pub fn update_project_last_used(&self, path: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE projects SET last_used_at = ?1 WHERE path = ?2",
            rusqlite::params![now, path],
        )?;
        Ok(())
    }
}

// ── Data types ─────────────────────────────────────────────────────

#[derive(Debug)]
pub struct PairedDevice {
    pub id: String,
    pub device_name: String,
    pub public_key: Vec<u8>,
    pub jwt_secret: String,
    pub paired_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

// ── Helpers ────────────────────────────────────────────────────────

/// Resolve `~/` (and `~\` on Windows) at the start of a path to the
/// user's home directory.
fn resolve_path(raw: &str) -> Result<PathBuf> {
    if raw.starts_with("~/") || raw.starts_with("~\\") {
        let home = dirs::home_dir().context("could not determine home directory")?;
        Ok(home.join(&raw[2..]))
    } else {
        Ok(PathBuf::from(raw))
    }
}

/// Parse an RFC 3339 datetime string, falling back to `Utc::now()` on error.
fn parse_datetime(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

// ── Tests ──────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use codeck_core::protocol::ChangeType;

    #[test]
    fn tables_created() {
        let storage = Storage::in_memory().unwrap();
        // Verify tables exist by running queries against them
        let conn = storage.conn.lock().unwrap();
        let _: i64 = conn
            .query_row("SELECT count(*) FROM paired_devices", [], |r| r.get(0))
            .unwrap();
        let _: i64 = conn
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        let _: i64 = conn
            .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))
            .unwrap();
    }

    #[test]
    fn paired_device_roundtrip() {
        let storage = Storage::in_memory().unwrap();

        storage
            .save_paired_device("dev1", "My Phone", b"pubkey123", "jwt-secret")
            .unwrap();

        let device = storage.get_paired_device("dev1").unwrap().unwrap();
        assert_eq!(device.id, "dev1");
        assert_eq!(device.device_name, "My Phone");
        assert_eq!(device.public_key, b"pubkey123");
        assert_eq!(device.jwt_secret, "jwt-secret");
        assert!(device.last_seen_at.is_none());

        // Update last_seen
        storage.update_device_last_seen("dev1").unwrap();
        let device = storage.get_paired_device("dev1").unwrap().unwrap();
        assert!(device.last_seen_at.is_some());

        // Non-existent device
        assert!(storage.get_paired_device("nope").unwrap().is_none());
    }

    #[test]
    fn session_save_and_get() {
        let storage = Storage::in_memory().unwrap();

        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();

        storage
            .save_session(id1, "/project", "fix bug", None, &[], true, 1500)
            .unwrap();
        storage
            .save_session(
                id2,
                "/project",
                "add feature",
                Some("output..."),
                &[FileChange {
                    path: "src/main.rs".into(),
                    change_type: ChangeType::Modified,
                    diff: None,
                    lines_added: 5,
                    lines_removed: 2,
                }],
                true,
                3000,
            )
            .unwrap();

        let sessions = storage.get_sessions(Some("/project"), 10).unwrap();
        assert_eq!(sessions.len(), 2);
        // Most recent first
        assert_eq!(sessions[0].prompt, "add feature");
        assert_eq!(sessions[0].files_changed, 1);
        assert_eq!(sessions[1].prompt, "fix bug");
        assert_eq!(sessions[1].files_changed, 0);
    }

    #[test]
    fn session_limit() {
        let storage = Storage::in_memory().unwrap();

        for i in 0..5 {
            storage
                .save_session(
                    Uuid::new_v4(),
                    "/proj",
                    &format!("prompt {i}"),
                    None,
                    &[],
                    true,
                    100,
                )
                .unwrap();
        }

        let sessions = storage.get_sessions(Some("/proj"), 3).unwrap();
        assert_eq!(sessions.len(), 3);
    }

    #[test]
    fn session_get_all_projects() {
        let storage = Storage::in_memory().unwrap();

        storage
            .save_session(Uuid::new_v4(), "/proj-a", "a", None, &[], true, 100)
            .unwrap();
        storage
            .save_session(Uuid::new_v4(), "/proj-b", "b", None, &[], true, 100)
            .unwrap();

        // None = all projects
        let sessions = storage.get_sessions(None, 10).unwrap();
        assert_eq!(sessions.len(), 2);
    }

    #[test]
    fn project_save_and_get() {
        let storage = Storage::in_memory().unwrap();

        storage.save_project("/home/user/app", "app").unwrap();
        storage.save_project("/home/user/lib", "lib").unwrap();

        let projects = storage.get_projects().unwrap();
        assert_eq!(projects.len(), 2);

        // Update last_used
        storage
            .update_project_last_used("/home/user/app")
            .unwrap();
        let projects = storage.get_projects().unwrap();
        // "app" should be first (most recently used)
        assert_eq!(projects[0].name, "app");
        assert!(projects[0].last_used.is_some());
    }

    #[test]
    fn project_save_is_idempotent() {
        let storage = Storage::in_memory().unwrap();

        storage.save_project("/proj", "proj").unwrap();
        storage.save_project("/proj", "proj").unwrap(); // INSERT OR IGNORE
        let projects = storage.get_projects().unwrap();
        assert_eq!(projects.len(), 1);
    }

    #[test]
    fn resolve_tilde_path() {
        let resolved = resolve_path("~/foo/bar.db").unwrap();
        let home = dirs::home_dir().unwrap();
        assert_eq!(resolved, home.join("foo/bar.db"));
    }

    #[test]
    fn resolve_absolute_path() {
        let resolved = resolve_path("/tmp/test.db").unwrap();
        assert_eq!(resolved, PathBuf::from("/tmp/test.db"));
    }
}
