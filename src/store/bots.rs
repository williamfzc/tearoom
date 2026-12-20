//! Bot persistence: global identity CRUD and safe Project membership guards.
use super::projects::prepare_project_delete_tx;
use super::staged_queue::pause_staged_for_bot_tx;
use super::Store;
use crate::core::{generate_id, valid_bot_name, valid_id, Bot};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use std::fs;
use std::path::{Path, PathBuf};

impl Store {
    pub fn bot_home_dir(&self, bot_id: &str) -> PathBuf {
        self.root.join("bots").join(bot_id)
    }

    pub(crate) fn bot_id_at_path(&self, path: &Path) -> Result<Option<String>> {
        let (Ok(path), Ok(homes)) = (path.canonicalize(), self.root.join("bots").canonicalize())
        else {
            return Ok(None);
        };
        let id = path
            .strip_prefix(homes)
            .ok()
            .and_then(|relative| relative.iter().next())
            .and_then(|id| id.to_str());
        match id {
            Some(id) => Ok(self.get_bot(id)?.map(|bot| bot.id)),
            None => Ok(None),
        }
    }
    pub fn create_bot(&self, name: &str, command: &[String]) -> Result<Bot> {
        let name = name.trim();
        validate_bot_fields(name, command)?;
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_name_available(&tx, name, None)?;
        let mut id = generate_id(name, "bot");
        while !valid_id(&id) || id_or_name_taken(&tx, &id)? {
            id = generate_id(name, "bot");
        }
        let created = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO bots(id,name,command_json,created) VALUES(?1,?2,?3,?4)",
            params![id, name, serde_json::to_string(command)?, created],
        )?;
        let direct_id = ensure_direct_project_tx(&tx, &id, name)?;
        tx.commit()?;
        drop(conn);
        self.ensure_project_files_dir(&direct_id)?;
        let home = self.bot_home_dir(&id);
        fs::create_dir_all(home.join("memory"))?;
        Ok(Bot {
            id,
            name: name.to_owned(),
            command: command.to_vec(),
            created,
        })
    }
    pub fn update_bot(
        &self,
        bot_ref: &str,
        new_name: Option<&str>,
        new_command: Option<&[String]>,
    ) -> Result<Bot> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut bot = resolve_bot_tx(&tx, bot_ref)?;
        if let Some(name) = new_name {
            let name = name.trim();
            if !valid_bot_name(name) {
                bail!("invalid bot name {name:?}")
            }
            ensure_name_available(&tx, name, Some(&bot.id))?;
            bot.name = name.to_owned();
        }
        if let Some(command) = new_command {
            validate_command(command)?;
            bot.command = command.to_vec();
        }
        tx.execute(
            "UPDATE bots SET name=?1,command_json=?2 WHERE id=?3",
            params![bot.name, serde_json::to_string(&bot.command)?, bot.id],
        )?;
        tx.execute(
            "UPDATE projects SET title=?1 WHERE direct_bot_id=?2",
            params![bot.name, bot.id],
        )?;
        tx.commit()?;
        Ok(bot)
    }
    pub fn delete_bot(&self, bot_ref: &str, confirm: bool) -> Result<Bot> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        let members: i64 = tx.query_row(
            "SELECT COUNT(*) FROM project_bots pb
             JOIN projects p ON p.id=pb.project_id
             WHERE pb.bot_id=?1 AND p.direct_bot_id IS NULL AND p.side_bot_id IS NULL",
            [&bot.id],
            |r| r.get(0),
        )?;
        if members > 0 {
            bail!(
                "bot {:?} ({}) is still on {members} Project(s); remove it first",
                bot.name,
                bot.id
            )
        }
        let unread: i64 = tx.query_row(
            "SELECT COUNT(*) FROM bot_inbox bi
             JOIN projects p ON p.id=bi.project_id
             WHERE bi.bot_id=?1 AND bi.acked_at IS NULL
               AND p.direct_bot_id IS NULL AND p.side_bot_id IS NULL",
            [&bot.id],
            |r| r.get(0),
        )?;
        if unread > 0 && !confirm {
            bail!(
                "bot {:?} has unread inbox items; repeat with --confirm",
                bot.name
            )
        }
        if !confirm && self.bot_home_dir(&bot.id).exists() {
            bail!("bot {:?} has a home; repeat with --confirm", bot.name)
        }
        let mut stmt =
            tx.prepare("SELECT id FROM projects WHERE direct_bot_id=?1 OR side_bot_id=?1")?;
        let owned_ids = stmt
            .query_map([&bot.id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut owned_tasks = Vec::new();
        for pid in &owned_ids {
            owned_tasks.extend(prepare_project_delete_tx(&tx, pid)?);
            tx.execute("DELETE FROM projects WHERE id=?1", [pid])?;
        }
        pause_staged_for_bot_tx(&tx, &bot.id, None)?;
        tx.execute("DELETE FROM bots WHERE id=?1", [&bot.id])?;
        tx.commit()?;
        drop(conn);
        for dir in owned_ids.iter().map(|id| self.project_dir(id)).chain(
            owned_tasks
                .iter()
                .map(|id| self.root.join("tasks").join(id)),
        ) {
            if dir.exists() {
                fs::remove_dir_all(dir)?;
            }
        }
        let home = self.bot_home_dir(&bot.id);
        if home.exists() {
            fs::remove_dir_all(home)?;
        }
        Ok(bot)
    }
    pub fn get_bot(&self, id: &str) -> Result<Option<Bot>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id,name,command_json,created FROM bots WHERE id=?1",
            [id],
            read_bot_row,
        )
        .optional()
        .map_err(Into::into)
    }
    pub fn resolve_bot(&self, reference: &str) -> Result<Bot> {
        let conn = self.conn()?;
        resolve_bot_tx(&conn, reference)
    }
    pub fn list_bots(&self) -> Result<Vec<Bot>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT id,name,command_json,created FROM bots ORDER BY created,id")?;
        let out = stmt
            .query_map([], read_bot_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(out)
    }
}
pub(crate) fn resolve_bot_tx(conn: &rusqlite::Connection, reference: &str) -> Result<Bot> {
    let key = reference
        .trim()
        .strip_prefix('@')
        .unwrap_or(reference.trim());
    if key.is_empty() {
        bail!("bot reference is required")
    }
    if let Some(bot) = conn
        .query_row(
            "SELECT id,name,command_json,created FROM bots WHERE id=?1",
            [key],
            read_bot_row,
        )
        .optional()?
    {
        return Ok(bot);
    }
    conn.query_row(
        "SELECT id,name,command_json,created FROM bots WHERE name=?1",
        [key],
        read_bot_row,
    )
    .optional()?
    .with_context(|| format!("unknown bot {reference:?}"))
}
fn read_bot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
    let command = serde_json::from_str(&row.get::<_, String>(2)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Bot {
        id: row.get(0)?,
        name: row.get(1)?,
        command,
        created: row.get(3)?,
    })
}
fn validate_bot_fields(name: &str, command: &[String]) -> Result<()> {
    if !valid_bot_name(name) {
        bail!("invalid bot name {name:?}")
    }
    validate_command(command)
}
fn validate_command(command: &[String]) -> Result<()> {
    if command.first().is_none_or(|arg| arg.trim().is_empty()) {
        bail!("--command is required and cannot be empty")
    }
    Ok(())
}
fn ensure_name_available(
    conn: &rusqlite::Connection,
    name: &str,
    ignore: Option<&str>,
) -> Result<()> {
    let hit: Option<String> = conn
        .query_row(
            "SELECT id FROM bots WHERE(name=?1 OR id=?1) AND(?2 IS NULL OR id!=?2)",
            params![name, ignore],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = hit {
        bail!("bot name {name:?} conflicts with existing bot {id:?}")
    }
    Ok(())
}
fn id_or_name_taken(conn: &rusqlite::Connection, id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM bots WHERE id=?1 OR name=?1",
        [id],
        |r| r.get::<_, i64>(0),
    )? != 0)
}

/// Ensure a Bot's implicit single-Bot direct Project exists inside `tx`.
pub(super) fn ensure_direct_project_tx(
    tx: &Transaction<'_>,
    bot_id: &str,
    bot_name: &str,
) -> Result<String> {
    if let Some(existing) = tx
        .query_row(
            "SELECT id FROM projects WHERE direct_bot_id=?1",
            [bot_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(existing);
    }
    let mut id = generate_id(bot_name, "direct");
    while !valid_id(&id)
        || tx.query_row("SELECT COUNT(*) FROM projects WHERE id=?1", [&id], |r| {
            r.get::<_, i64>(0)
        })? != 0
    {
        id = generate_id(bot_name, "direct");
    }
    tx.execute(
        "INSERT INTO counters(name,value) VALUES('direct_project_number',-1)
         ON CONFLICT(name) DO UPDATE SET value=value-1",
        [],
    )?;
    let number: i64 = tx.query_row(
        "SELECT value FROM counters WHERE name='direct_project_number'",
        [],
        |r| r.get(0),
    )?;
    let created = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO projects(id,number,title,created,direct_bot_id) VALUES(?1,?2,?3,?4,?5)",
        params![id, number, bot_name, created, bot_id],
    )?;
    tx.execute(
        "INSERT INTO project_bots(project_id,bot_id,position) VALUES(?1,?2,0)",
        params![id, bot_id],
    )?;
    Ok(id)
}
