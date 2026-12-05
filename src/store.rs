//! Format-5 hybrid Store: single user workspace (`~/.tearoom` / `TEAROOM_HOME`)
//! combining `tearoom.sqlite` (WAL, user_version=5) with `bots/` and `rooms/` dirs.
pub mod bots;
pub mod dispatch_db;
pub mod records;
pub mod rooms;
pub mod wake_db;
pub mod wake_rows;

use anyhow::{bail, Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const STORE_FORMAT: u32 = 5;

const SCHEMA_SQL: &str = r#"
CREATE TABLE bots (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,
    command_json TEXT NOT NULL,
    created      TEXT NOT NULL
);

CREATE TABLE counters (
    name  TEXT    PRIMARY KEY,
    value INTEGER NOT NULL
);

CREATE TABLE rooms (
    id          TEXT    PRIMARY KEY,
    number      INTEGER NOT NULL UNIQUE,
    title       TEXT    NOT NULL,
    kind        TEXT    NOT NULL DEFAULT 'project' CHECK (kind IN ('project','direct')),
    parent      TEXT    NULL REFERENCES rooms(id) ON DELETE RESTRICT,
    coordinator TEXT    NULL REFERENCES bots(id)  ON DELETE RESTRICT,
    created     TEXT    NOT NULL
);
CREATE INDEX idx_rooms_parent ON rooms(parent);

CREATE TABLE room_bots (
    room_id  TEXT    NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    bot_id   TEXT    NOT NULL REFERENCES bots(id)  ON DELETE RESTRICT,
    position INTEGER NOT NULL,
    PRIMARY KEY (room_id, bot_id)
);
CREATE INDEX idx_room_bots_bot ON room_bots(bot_id);

CREATE TABLE room_tags (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    tag     TEXT NOT NULL,
    PRIMARY KEY (room_id, tag)
);
CREATE INDEX idx_room_tags_tag ON room_tags(tag);

CREATE TABLE records (
    room_id TEXT    NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    seq     INTEGER NOT NULL,
    author  TEXT    NOT NULL,
    at      TEXT    NOT NULL,
    content TEXT    NOT NULL,
    PRIMARY KEY (room_id, seq)
);

CREATE TABLE idempotency (
    room_id     TEXT    NOT NULL,
    author      TEXT    NOT NULL,
    key         TEXT    NOT NULL,
    fingerprint TEXT    NOT NULL,
    seq         INTEGER NOT NULL,
    PRIMARY KEY (room_id, author, key),
    FOREIGN KEY (room_id, seq) REFERENCES records(room_id, seq) ON DELETE CASCADE
);

CREATE TABLE dispatch_cursors (
    room_id  TEXT    PRIMARY KEY REFERENCES rooms(id) ON DELETE CASCADE,
    last_seq INTEGER NOT NULL
);

CREATE TABLE deliveries (
    room_id           TEXT    NOT NULL,
    seq               INTEGER NOT NULL,
    bot_id            TEXT    NOT NULL,
    panel             TEXT    NOT NULL,
    state             TEXT    NOT NULL CHECK (state IN ('pending','submitting','submitted','completed','skipped','unknown')),
    error             TEXT    NOT NULL DEFAULT '',
    source_child_room TEXT    NULL,
    attempts          INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (room_id, seq, bot_id),
    FOREIGN KEY (room_id, seq) REFERENCES records(room_id, seq) ON DELETE CASCADE
);
CREATE INDEX idx_deliveries_room_bot_state ON deliveries(room_id, bot_id, state);

CREATE TABLE active_panels (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    bot_id  TEXT NOT NULL,
    PRIMARY KEY (room_id, bot_id)
);
"#;

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn workspace_root() -> Result<PathBuf> {
        if let Some(val) = std::env::var_os("TEAROOM_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(val));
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
        reject_retired(&root)?;
        let db = root.join("tearoom.sqlite");
        if !db.is_file() {
            bail!("no workspace: run 'tearoom bot create' first");
        }
        let conn = open_conn(&db, false)?;
        check_version(&conn)?;
        Ok(Self {
            root,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_or_init(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        reject_retired(&root)?;
        let db = root.join("tearoom.sqlite");
        if db.is_file() {
            return Self::open(root);
        }
        fs::create_dir_all(root.join("bots"))?;
        fs::create_dir_all(root.join("rooms"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        let mut conn = open_conn(&db, true)?;
        let tx = conn.transaction()?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            tx.execute_batch(SCHEMA_SQL)?;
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

    pub(crate) fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        Ok(self.conn.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn reject_retired(root: &Path) -> Result<()> {
    if root.join("store.json").exists() || root.join(".tearoom").join("store.json").exists() {
        bail!("incompatible store format 4 (store.json): format 5 required");
    }
    if root.join("rooms").is_dir() && !root.join("tearoom.sqlite").exists() {
        bail!("incompatible legacy workspace without tearoom.sqlite: format 5 required");
    }
    Ok(())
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

/// Adds the delivery launch counter to workspaces opened by earlier builds.
fn migrate_deliveries_attempts(conn: &Connection) -> Result<()> {
    let has_deliveries: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'deliveries'",
        [],
        |r| r.get(0),
    )?;
    if has_deliveries == 0 {
        return Ok(());
    }
    let has_attempts: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('deliveries') WHERE name = 'attempts'",
        [],
        |r| r.get(0),
    )?;
    if has_attempts == 0 {
        conn.execute(
            "ALTER TABLE deliveries ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

fn check_version(conn: &Connection) -> Result<()> {
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if matches!(version, 2 | 3) {
        bail!("legacy store format {version} requires an earlier Tearoom version to migrate");
    }
    if version != STORE_FORMAT {
        bail!("incompatible store format {version}: format {STORE_FORMAT} required");
    }
    let has_tables: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('counters', 'room_tags')",
        [],
        |r| r.get(0),
    )?;
    if has_tables != 2 {
        bail!("incompatible store format 5 (missing counters/room_tags): recreate workspace");
    }
    let has_kind: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('rooms') WHERE name = 'kind'",
        [],
        |r| r.get(0),
    )?;
    if has_kind != 1 {
        bail!("incompatible store format 5 (missing rooms.kind): recreate workspace");
    }
    migrate_deliveries_attempts(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_missing_and_retired_formats() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Store::open(dir.path())
            .unwrap_err()
            .to_string()
            .contains("no workspace"));

        let f4 = tempfile::tempdir().unwrap();
        fs::write(f4.path().join("store.json"), "{}").unwrap();
        assert!(Store::open(f4.path())
            .unwrap_err()
            .to_string()
            .contains("format 4"));
        assert!(Store::open_or_init(f4.path())
            .unwrap_err()
            .to_string()
            .contains("format 4"));

        let legacy_dir = tempfile::tempdir().unwrap();
        fs::create_dir(legacy_dir.path().join("rooms")).unwrap();
        assert!(Store::open_or_init(legacy_dir.path())
            .unwrap_err()
            .to_string()
            .contains("legacy workspace"));

        let v3 = tempfile::tempdir().unwrap();
        let conn = Connection::open(v3.path().join("tearoom.sqlite")).unwrap();
        conn.pragma_update(None, "user_version", 3u32).unwrap();
        drop(conn);
        assert!(Store::open(v3.path())
            .unwrap_err()
            .to_string()
            .contains("legacy store format 3"));
    }

    #[test]
    fn refuses_format_5_database_missing_rooms_kind() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
            conn.pragma_update(None, "user_version", 5u32).unwrap();
            conn.execute_batch(
                "CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
                 CREATE TABLE room_tags (room_id TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (room_id, tag));
                 CREATE TABLE rooms (
                     id          TEXT PRIMARY KEY,
                     number      INTEGER NOT NULL UNIQUE,
                     title       TEXT NOT NULL,
                     parent      TEXT NULL,
                     coordinator TEXT NULL,
                     created     TEXT NOT NULL
                 );",
            )
            .unwrap();
        }
        assert!(Store::open(dir.path())
            .unwrap_err()
            .to_string()
            .contains("missing rooms.kind"));
    }

    #[test]
    fn open_or_init_creates_format_5_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        assert!(store.db_path().is_file());
        assert!(store.root().join("bots").is_dir());
        assert!(store.root().join("rooms").is_dir());
        assert!(Store::open(dir.path()).is_ok());
    }

    #[test]
    fn opening_a_workspace_adds_the_missing_deliveries_attempts_column() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
            conn.pragma_update(None, "user_version", 5u32).unwrap();
            conn.execute_batch(
                "CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
                 CREATE TABLE room_tags (room_id TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (room_id, tag));
                 CREATE TABLE rooms (
                     id          TEXT PRIMARY KEY,
                     number      INTEGER NOT NULL UNIQUE,
                     title       TEXT NOT NULL,
                     kind        TEXT NOT NULL DEFAULT 'project',
                     parent      TEXT NULL,
                     coordinator TEXT NULL,
                     created     TEXT NOT NULL
                 );
                 CREATE TABLE deliveries (
                     room_id TEXT NOT NULL,
                     seq     INTEGER NOT NULL,
                     bot_id  TEXT NOT NULL,
                     panel   TEXT NOT NULL,
                     state   TEXT NOT NULL,
                     error   TEXT NOT NULL DEFAULT '',
                     PRIMARY KEY (room_id, seq, bot_id)
                 );",
            )
            .unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        let conn = store.conn().unwrap();
        let has_attempts: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('deliveries') WHERE name = 'attempts'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_attempts, 1);
    }
}
