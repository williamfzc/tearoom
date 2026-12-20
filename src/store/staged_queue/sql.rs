//! Private SQLite query and row-mapping helpers for `store::staged_queue`.
use super::{QueueScope, StagedMessage};
use crate::core::OWNER_AUTHOR;
use crate::store::{
    attachments, bots::resolve_bot_tx, projects::resolve_project_tx, tasks::resolve_task_tx, Store,
};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde_json::Value;

pub(super) const SELECT_COLS: &str =
    "id,scope_type,scope_id,author,target_bots_json,content_json,position,paused,created,updated";

pub(super) fn resolve_scope_tx(
    conn: &rusqlite::Connection,
    scope_type: QueueScope,
    scope_ref: &str,
) -> Result<String> {
    match scope_type {
        QueueScope::Project => Ok(resolve_project_tx(conn, scope_ref)?.id),
        QueueScope::Task => Ok(resolve_task_tx(conn, scope_ref)?.id),
    }
}

pub(super) fn resolve_target_bots_tx(
    tx: &Transaction<'_>,
    scope_type: QueueScope,
    scope_id: &str,
    raw: &[String],
) -> Result<Vec<String>> {
    let roster = (scope_type == QueueScope::Project)
        .then(|| resolve_project_tx(tx, scope_id))
        .transpose()?
        .map(|p| p.bots);
    let mut out = Vec::new();
    for item in raw {
        let token = item.trim().trim_start_matches('@');
        if token.is_empty() || token.eq_ignore_ascii_case(OWNER_AUTHOR) {
            continue;
        }
        let bot = resolve_bot_tx(tx, token)?;
        if let Some(ref bots) = roster {
            if !bots.iter().any(|id| id == &bot.id) {
                bail!("Bot {:?} is not on the Project roster", bot.name);
            }
        }
        if !out.contains(&bot.id) {
            out.push(bot.id);
        }
    }
    Ok(out)
}

pub(super) fn get_staged_tx(tx: &Transaction<'_>, id: &str) -> Result<StagedMessage> {
    tx.query_row(
        &format!("SELECT {SELECT_COLS} FROM staged_messages WHERE id=?1"),
        params![id],
        read_staged_row,
    )
    .optional()?
    .ok_or_else(|| anyhow!("staged message {id:?} not found"))
}

pub(super) fn list_matching_tx(
    conn: &rusqlite::Connection,
    scope_type: QueueScope,
    scope_id: Option<&str>,
) -> Result<Vec<StagedMessage>> {
    let rows = if let Some(sid) = scope_id {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLS} FROM staged_messages WHERE scope_type=?1 AND scope_id=?2 ORDER BY position ASC, created ASC"
        ))?;
        let out = stmt
            .query_map(params![scope_type.as_str(), sid], read_staged_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out
    } else {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLS} FROM staged_messages WHERE scope_type=?1 ORDER BY created ASC, position ASC"
        ))?;
        let out = stmt
            .query_map(params![scope_type.as_str()], read_staged_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out
    };
    Ok(rows)
}

pub(super) fn find_next_unpaused_tx(
    tx: &Transaction<'_>,
    scope_type: QueueScope,
    scope_id: Option<&str>,
    bot_id: &str,
) -> Result<Option<StagedMessage>> {
    Ok(list_matching_tx(tx, scope_type, scope_id)?
        .into_iter()
        .find(|m| !m.paused && m.target_bots.iter().any(|id| id == bot_id)))
}

pub(super) fn validate_staged_content(
    store: &Store,
    scope_type: QueueScope,
    scope_id: &str,
    content: &Value,
) -> Result<()> {
    if !content.is_object() {
        bail!("staged message content must be a JSON object");
    }
    let refs = attachments::from_content(content)?;
    let dir = match scope_type {
        QueueScope::Project => store.project_files_dir(scope_id),
        QueueScope::Task => store.task_files_dir(scope_id),
    };
    attachments::validate(&dir, &refs)
}

pub(super) fn read_staged_row(row: &Row<'_>) -> rusqlite::Result<StagedMessage> {
    let scope_raw: String = row.get(1)?;
    let scope_type = QueueScope::parse(&scope_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, e.into())
    })?;
    let target_bots: Vec<String> =
        serde_json::from_str(&row.get::<_, String>(4)?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
        })?;
    let content: Value = serde_json::from_str(&row.get::<_, String>(5)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(StagedMessage {
        id: row.get(0)?,
        scope_type,
        scope_id: row.get(2)?,
        author: row.get(3)?,
        target_bots,
        content,
        position: row.get(6)?,
        paused: row.get::<_, i64>(7)? != 0,
        created: row.get(8)?,
        updated: row.get(9)?,
    })
}

pub(super) fn commit_staged_tx(
    store: &Store,
    tx: &rusqlite::Transaction<'_>,
    staged: &StagedMessage,
) -> Result<crate::core::Record> {
    if tx.execute(
        "DELETE FROM staged_messages WHERE id=?1",
        params![staged.id],
    )? == 0
    {
        bail!("staged message {:?} no longer exists", staged.id);
    }
    let content_str = serde_json::to_string(&staged.content)?;
    let req = crate::core::AppendRequest {
        author: &staged.author,
        content: &content_str,
        idempotency_key: "",
        allow_runtime_author: false,
    };
    match staged.scope_type {
        QueueScope::Project => store.append_project_tx(tx, &staged.scope_id, req),
        QueueScope::Task => {
            store.append_task_comment_tx(tx, &staged.scope_id, req, &staged.target_bots)
        }
    }
}

/// Remove queued messages with their deleted scope in the same transaction.
pub(in crate::store) fn delete_staged_scope_tx(
    tx: &rusqlite::Transaction<'_>,
    scope: QueueScope,
    id: &str,
) -> Result<()> {
    tx.execute(
        "DELETE FROM staged_messages WHERE scope_type=?1 AND scope_id=?2",
        params![scope.as_str(), id],
    )?;
    Ok(())
}

/// Preserve queued content when its target Bot leaves or is deleted.
pub(in crate::store) fn pause_staged_for_bot_tx(
    tx: &rusqlite::Transaction<'_>,
    bot: &str,
    project: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE staged_messages SET paused=1,updated=?3
         WHERE paused=0 AND (?2 IS NULL OR (scope_type='project' AND scope_id=?2))
           AND EXISTS (SELECT 1 FROM json_each(target_bots_json) WHERE value=?1)",
        params![bot, project, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// Older Format-6 writers could delete a scope without its queue. Keep
/// that content recoverable and out of the cross-Task delivery order.
pub(in crate::store) fn pause_orphaned_messages(conn: &rusqlite::Connection) -> Result<()> {
    const ORPHAN: &str = "paused=0 AND (
        (scope_type='task' AND NOT EXISTS (SELECT 1 FROM tasks WHERE id=scope_id)) OR
        (scope_type='project' AND NOT EXISTS (SELECT 1 FROM projects WHERE id=scope_id)))";
    // A normal workspace open must not take a write lock.
    let found: bool = conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM staged_messages WHERE {ORPHAN})"),
        [],
        |row| row.get(0),
    )?;
    if found {
        conn.execute(
            &format!("UPDATE staged_messages SET paused=1,updated=?1 WHERE {ORPHAN}"),
            [Utc::now().to_rfc3339()],
        )?;
    }
    Ok(())
}
