//! Format-6 workspace seam: the one per-user directory, the format gate on
//! `tearoom.sqlite`, and SQLite transactions plus durable artifact paths.
//! Domain operations live in the focused Store extension modules.
pub mod attachments;
mod bot_threads;
pub mod bots;
pub mod inbox;
pub mod knocks;
pub mod projects;
mod record_effects;
pub mod records;
pub mod schema;
mod streams;
mod task_assignees;
mod task_events;
mod task_handoffs;
pub mod task_knocks;
pub mod task_mail;
mod task_status;
pub mod task_workspace;
pub mod tasks;
pub mod theme;
pub mod wake_db;
pub mod wake_rows;
mod worker_launch;
pub mod worker_policy;
pub mod workers;

use anyhow::{bail, Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const STORE_FORMAT: u32 = 6;

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn workspace_root() -> Result<PathBuf> {
        if let Some(home) = std::env::var_os("TEAROOM_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(home));
        }
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .context("cannot locate HOME directory (set TEAROOM_HOME)")?;
        Ok(home.join(".tearoom"))
    }
    pub fn open_default() -> Result<Self> {
        Self::open(Self::workspace_root()?)
    }
    pub fn open_or_init_default() -> Result<Self> {
        Self::open_or_init(Self::workspace_root()?)
    }
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        Self::reject_retired(&root)?;
        let db = root.join("tearoom.sqlite");
        if !db.is_file() {
            bail!("no workspace: run 'tearoom project create' or 'tearoom bot create' first");
        }
        let mut conn = open_conn(&db, false)?;
        check_version(&conn)?;
        ensure_schema_extensions(&mut conn, &root)?;
        Ok(Self {
            root,
            conn: Arc::new(Mutex::new(conn)),
        })
    }
    pub fn open_or_init(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        Self::reject_retired(&root)?;
        let db = root.join("tearoom.sqlite");
        if db.is_file() {
            return Self::open(root);
        }
        fs::create_dir_all(root.join("bots"))?;
        fs::create_dir_all(root.join("projects"))?;
        fs::create_dir_all(root.join("tasks"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        let mut conn = open_conn(&db, true)?;
        let tx = conn.transaction()?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            tx.execute_batch(schema::SCHEMA)?;
            tx.pragma_update(None, "user_version", STORE_FORMAT)?;
        } else if version != STORE_FORMAT {
            bail!("incompatible store format {version}: format {STORE_FORMAT} required");
        }
        tx.commit()?;
        Ok(Self {
            root,
            conn: Arc::new(Mutex::new(conn)),
        })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn db_path(&self) -> PathBuf {
        self.root.join("tearoom.sqlite")
    }
    pub fn project_files_dir(&self, id: &str) -> PathBuf {
        self.root.join("projects").join(id).join("files")
    }
    pub fn task_files_dir(&self, id: &str) -> PathBuf {
        self.root.join("tasks").join(id).join("files")
    }
    pub(crate) fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        Ok(self.conn.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(crate) fn ensure_dir(path: &Path) -> Result<()> {
        fs::create_dir_all(path).map_err(Into::into)
    }
    /// The one retired-workspace gate: refuse a pre-Format-6 workspace at
    /// `root` with the cutover's fixed refusal. Every face — CLI and desktop —
    /// pays this same check before treating a root as a workspace.
    pub fn reject_retired(root: &Path) -> Result<()> {
        if root.join("store.json").exists() || root.join(".tearoom").join("store.json").exists() {
            bail!("incompatible store format 4 (store.json): format 6 required");
        }
        if root.join("rooms").is_dir() && !root.join("tearoom.sqlite").exists() {
            bail!("incompatible legacy workspace without tearoom.sqlite: format 6 required");
        }
        Ok(())
    }
}

fn open_conn(path: &Path, create: bool) -> Result<Connection> {
    let flags = if create {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let conn = Connection::open_with_flags(path, flags)
        .with_context(|| format!("open SQLite store {}", path.display()))?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    if create {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;",
        )?;
    } else {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
    }
    Ok(conn)
}
fn check_version(conn: &Connection) -> Result<()> {
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if matches!(version, 2 | 3) {
        bail!("legacy store format {version} requires an earlier Tearoom version to migrate");
    }
    if version != STORE_FORMAT {
        bail!("incompatible store format {version}: format {STORE_FORMAT} required");
    }
    for table in [
        "bots",
        "projects",
        "tasks",
        "project_records",
        "task_records",
        "workers",
    ] {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [table],
            |r| r.get(0),
        )?;
        if exists != 1 {
            bail!("incompatible store format 6 (missing {table}): recreate workspace");
        }
    }
    Ok(())
}

/// Apply additive Format-6 extensions on existing databases and backfill
/// implicit direct Projects for Bots created before direct chat existed.
fn ensure_schema_extensions(conn: &mut Connection, root: &Path) -> Result<()> {
    let has_direct_col = has_column(conn, "projects", "direct_bot_id")?;
    let has_side_col = has_column(conn, "projects", "side_bot_id")?;
    let has_caller_task_col = has_column(conn, "workers", "caller_task_id")?;
    let has_task_workspace_col = has_column(conn, "tasks", "workspace")?;
    let has_assignees = has_table(conn, "task_assignees")?;
    let has_settings = has_table(conn, "workspace_settings")?;
    let has_task_mail = has_table(conn, "task_bot_inbox")?
        && has_table(conn, "task_bot_knocks")?
        && has_table(conn, "active_task_bot_panels")?;
    let needs_inbox_kind = schema::needs_bot_inbox_kind_migration(conn)?;
    let missing_direct: i64 = if has_direct_col {
        conn.query_row(
            "SELECT COUNT(*) FROM bots WHERE NOT EXISTS(SELECT 1 FROM projects WHERE direct_bot_id=bots.id)",
            [],
            |r| r.get(0),
        )?
    } else {
        1
    };
    if has_direct_col
        && has_side_col
        && has_caller_task_col
        && has_task_workspace_col
        && has_assignees
        && has_settings
        && has_task_mail
        && !needs_inbox_kind
        && missing_direct == 0
    {
        return Ok(());
    }
    let tx = conn.transaction()?;
    if !has_direct_col {
        tx.execute(
            "ALTER TABLE projects ADD COLUMN direct_bot_id TEXT NULL REFERENCES bots(id) ON DELETE CASCADE",
            [],
        )?;
    }
    if !has_side_col {
        tx.execute(
            "ALTER TABLE projects ADD COLUMN side_bot_id TEXT NULL REFERENCES bots(id) ON DELETE CASCADE",
            [],
        )?;
    }
    if !has_caller_task_col {
        tx.execute(
            "ALTER TABLE workers ADD COLUMN caller_task_id TEXT NULL REFERENCES tasks(id) ON DELETE SET NULL",
            [],
        )?;
    }
    if !has_task_workspace_col {
        tx.execute("ALTER TABLE tasks ADD COLUMN workspace TEXT NULL", [])?;
    }
    tx.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_projects_direct_bot ON projects(direct_bot_id) WHERE direct_bot_id IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_projects_side_bot ON projects(side_bot_id) WHERE side_bot_id IS NOT NULL;
         CREATE TABLE IF NOT EXISTS task_assignees (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
           bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, created TEXT NOT NULL,
           PRIMARY KEY(task_id, bot_id));
         CREATE INDEX IF NOT EXISTS idx_task_assignees_bot ON task_assignees(bot_id);
         CREATE TABLE IF NOT EXISTS workspace_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL,
           updated_at TEXT NOT NULL, updated_by TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS task_bot_inbox (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
           bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
           source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','wake')),
           ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
           PRIMARY KEY(task_id, bot_id, inbox_seq), UNIQUE(task_id, bot_id, source_key));
         CREATE INDEX IF NOT EXISTS idx_task_bot_inbox_unread ON task_bot_inbox(task_id, bot_id, inbox_seq) WHERE acked_at IS NULL;
         CREATE TABLE IF NOT EXISTS task_bot_knocks (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
           bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, panel TEXT NOT NULL,
           in_flight INTEGER NOT NULL DEFAULT 0, last_knock_seq INTEGER NOT NULL DEFAULT 0,
           launch_fails INTEGER NOT NULL DEFAULT 0, knock_retries INTEGER NOT NULL DEFAULT 0,
           next_retry_ms INTEGER NOT NULL DEFAULT 0, attention TEXT NOT NULL DEFAULT '',
           PRIMARY KEY(task_id, bot_id));
         CREATE TABLE IF NOT EXISTS active_task_bot_panels (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
           bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, PRIMARY KEY(task_id, bot_id));",
    )?;
    if needs_inbox_kind {
        schema::migrate_bot_inbox_kind_tx(&tx)?;
    }
    let mut stmt = tx.prepare(
        "SELECT id, name FROM bots WHERE NOT EXISTS(SELECT 1 FROM projects WHERE direct_bot_id=bots.id)",
    )?;
    let bots = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let mut created_dirs = Vec::new();
    for (bot_id, bot_name) in bots {
        created_dirs.push(bots::ensure_direct_project_tx(&tx, &bot_id, &bot_name)?);
    }
    tx.commit()?;
    for project_id in created_dirs {
        Store::ensure_dir(&root.join("projects").join(&project_id).join("files"))?;
    }
    Ok(())
}

fn has_column(conn: &Connection, table: &str, col: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols.iter().any(|name| name == col))
}

fn has_table(conn: &Connection, table: &str) -> Result<bool> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
        |r| r.get(0),
    )?;
    Ok(exists == 1)
}
