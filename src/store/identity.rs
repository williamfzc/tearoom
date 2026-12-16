//! Durable workspace identity persisted once in `workspace_settings`.
//! Proves Store continuity across address changes, restarts, and re-pairings.
use super::Store;
use crate::core::RUNTIME_AUTHOR;
use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const KEY: &str = "workspace_id";

pub(super) fn ensure_workspace_id(conn: &Connection) -> Result<String> {
    if let Some(id) = load_workspace_id(conn)? {
        return Ok(id);
    }
    let id = generate_workspace_id()?;
    let value_json = serde_json::to_string(&id)?;
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT OR IGNORE INTO workspace_settings (key, value_json, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4)",
        params![KEY, value_json, now, RUNTIME_AUTHOR],
    )?;
    load_workspace_id(conn)?.context("workspace_id missing after insert")
}

impl Store {
    pub fn workspace_id(&self) -> Result<String> {
        let conn = self.conn()?;
        ensure_workspace_id(&conn)
    }

    pub fn workspace_id_at(root: &Path) -> Option<String> {
        if root.as_os_str().is_empty() || !root.join("tearoom.sqlite").is_file() {
            return None;
        }
        Store::open(root).ok()?.workspace_id().ok()
    }
}

fn load_workspace_id(conn: &Connection) -> Result<Option<String>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM workspace_settings WHERE key = ?1",
            [KEY],
            |row| row.get(0),
        )
        .optional()?;
    match raw {
        Some(raw) => {
            let id: String = serde_json::from_str(&raw)?;
            Ok((!id.trim().is_empty()).then_some(id))
        }
        None => Ok(None),
    }
}

fn generate_workspace_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).context("generate workspace_id")?;
    let mut hex = String::with_capacity(3 + bytes.len() * 2);
    hex.push_str("ws-");
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}
