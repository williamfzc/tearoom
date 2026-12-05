//! Bot persistence: CRUD, immutable ID generation, and deletion guards.
use super::Store;
use crate::core::{generate_id, valid_id, Bot};
use crate::mentions::valid_bot_name;
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use std::fs;
use std::path::PathBuf;

impl Store {
    pub fn bot_home_dir(&self, bot_id: &str) -> PathBuf {
        self.root.join("bots").join(bot_id)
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
        let command_json = serde_json::to_string(command)?;
        tx.execute(
            "INSERT INTO bots (id, name, command_json, created) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, command_json, created],
        )?;
        tx.commit()?;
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
                bail!("invalid bot name {name:?}");
            }
            ensure_name_available(&tx, name, Some(&bot.id))?;
            let previous = bot.name.clone();
            bot.name = name.to_owned();
            // The direct Room is named after its Bot until the owner titles
            // it; a customized title is left alone.
            if let Some(direct) = super::rooms::direct_room_tx(&tx, &bot.id)? {
                if direct.title == previous {
                    tx.execute(
                        "UPDATE rooms SET title = ?1 WHERE id = ?2",
                        params![name, direct.id],
                    )?;
                }
            }
        }
        if let Some(command) = new_command {
            validate_command(command)?;
            bot.command = command.to_vec();
        }
        let command_json = serde_json::to_string(&bot.command)?;
        tx.execute(
            "UPDATE bots SET name = ?1, command_json = ?2 WHERE id = ?3",
            params![bot.name, command_json, bot.id],
        )?;
        tx.commit()?;
        Ok(bot)
    }

    /// Deleting a Bot also deletes its direct Room (the Bot's conversation with
    /// the owner), so a Bot that has one is deleted only with `confirm`.
    pub fn delete_bot(&self, bot_ref: &str, confirm: bool) -> Result<Bot> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        let direct = super::rooms::direct_room_tx(&tx, &bot.id)?;
        let room_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM room_bots rb JOIN rooms r ON r.id = rb.room_id
             WHERE rb.bot_id = ?1 AND r.kind = 'project'",
            params![bot.id],
            |r| r.get(0),
        )?;
        if room_count > 0 {
            bail!(
                "bot {:?} ({}) is still on {room_count} Room roster(s); remove it from every Room first",
                bot.name,
                bot.id
            );
        }
        let unresolved: i64 = tx.query_row(
            "SELECT COUNT(*) FROM deliveries WHERE bot_id = ?1 AND state IN ('pending','submitting','submitted','unknown')",
            params![bot.id],
            |r| r.get(0),
        )?;
        if unresolved > 0 {
            bail!(
                "bot {:?} ({}) still has {unresolved} unresolved delivery item(s); resolve them first",
                bot.name,
                bot.id
            );
        }
        if let Some(room) = &direct {
            if !confirm {
                bail!(
                    "bot {:?} ({}) has direct Room #{} ({}); deleting the Bot deletes that conversation too; repeat with --confirm",
                    bot.name,
                    bot.id,
                    room.number,
                    room.id
                );
            }
            let active: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM active_panels WHERE room_id = ?1)",
                params![room.id],
                |r| r.get(0),
            )?;
            if active {
                bail!("direct Room #{} still has an active panel; let it retire or stop the collaboration service before deleting the Bot", room.number);
            }
            tx.execute("DELETE FROM rooms WHERE id = ?1", params![room.id])?;
        }
        tx.execute(
            "DELETE FROM active_panels WHERE bot_id = ?1",
            params![bot.id],
        )?;
        tx.execute("DELETE FROM bots WHERE id = ?1", params![bot.id])?;
        tx.commit()?;
        if let Some(room) = &direct {
            let dir = self.root.join("rooms").join(&room.id);
            if dir.exists() {
                fs::remove_dir_all(&dir)
                    .with_context(|| format!("remove direct Room {}", dir.display()))?;
            }
        }
        let home = self.bot_home_dir(&bot.id);
        if home.exists() {
            fs::remove_dir_all(&home)
                .with_context(|| format!("remove bot home {}", home.display()))?;
        }
        Ok(bot)
    }

    pub fn get_bot(&self, bot_id: &str) -> Result<Option<Bot>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, name, command_json, created FROM bots WHERE id = ?1",
            params![bot_id],
            read_bot_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn resolve_bot(&self, bot_ref: &str) -> Result<Bot> {
        let conn = self.conn()?;
        resolve_bot_tx(&conn, bot_ref)
    }

    pub fn list_bots(&self) -> Result<Vec<Bot>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, command_json, created FROM bots ORDER BY created ASC, id ASC",
        )?;
        let rows = stmt.query_map([], read_bot_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }
}

pub(crate) fn resolve_bot_tx(conn: &rusqlite::Connection, bot_ref: &str) -> Result<Bot> {
    let key = bot_ref.trim().strip_prefix('@').unwrap_or(bot_ref.trim());
    if key.is_empty() {
        bail!("bot reference is required");
    }
    if let Some(bot) = conn
        .query_row(
            "SELECT id, name, command_json, created FROM bots WHERE id = ?1",
            params![key],
            read_bot_row,
        )
        .optional()?
    {
        return Ok(bot);
    }
    conn.query_row(
        "SELECT id, name, command_json, created FROM bots WHERE name = ?1",
        params![key],
        read_bot_row,
    )
    .optional()?
    .with_context(|| format!("unknown bot {bot_ref:?}"))
}

fn read_bot_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bot> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let command_json: String = row.get(2)?;
    let created: String = row.get(3)?;
    let command: Vec<String> = serde_json::from_str(&command_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Bot {
        id,
        name,
        command,
        created,
    })
}

fn validate_bot_fields(name: &str, command: &[String]) -> Result<()> {
    if !valid_bot_name(name) {
        bail!("invalid bot name {name:?}");
    }
    validate_command(command)
}

fn validate_command(command: &[String]) -> Result<()> {
    if command.first().is_none_or(|arg| arg.trim().is_empty()) {
        bail!("--command is required and cannot be empty");
    }
    Ok(())
}

fn ensure_name_available(
    conn: &rusqlite::Connection,
    name: &str,
    ignore_id: Option<&str>,
) -> Result<()> {
    let conflict: Option<String> = conn
        .query_row(
            "SELECT id FROM bots WHERE (name = ?1 OR id = ?1) AND (?2 IS NULL OR id != ?2)",
            params![name, ignore_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(other) = conflict {
        bail!("bot name {name:?} conflicts with existing bot {other:?}");
    }
    Ok(())
}

fn id_or_name_taken(conn: &rusqlite::Connection, token: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bots WHERE id = ?1 OR name = ?1",
        params![token],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_crud_rename_and_delete_guards() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let cmd = vec!["pi".to_owned(), "--model".to_owned(), "fast".to_owned()];
        let bot = store.create_bot("Builder", &cmd).unwrap();
        assert!(bot.id.starts_with("builder-"));
        assert!(store.create_bot("Builder", &cmd).is_err());
        assert!(store.create_bot(&bot.id, &cmd).is_err());

        let renamed = store.update_bot(&bot.id, Some("Maker"), None).unwrap();
        assert_eq!(renamed.id, bot.id);
        assert_eq!(renamed.name, "Maker");
        assert_eq!(store.resolve_bot("Maker").unwrap().id, bot.id);
        assert_eq!(store.resolve_bot(&bot.id).unwrap().name, "Maker");

        store
            .create_room("Proj", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();
        assert!(store
            .delete_bot(&bot.id, false)
            .unwrap_err()
            .to_string()
            .contains("roster"));
    }

    #[test]
    fn a_direct_room_title_follows_its_bot_until_the_owner_titles_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Solo", &["pi".into()]).unwrap();
        let (direct, _) = store.ensure_direct_room(&bot.id).unwrap();

        store.update_bot(&bot.id, Some("Renamed"), None).unwrap();
        assert_eq!(
            store.get_room(&direct.id).unwrap().unwrap().title,
            "Renamed",
            "the direct Room keeps following its Bot"
        );

        let customized = store
            .update_room(
                &direct.id,
                &crate::store::rooms::RoomUpdate {
                    title: Some("Mine"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(customized.title, "Mine");
        store.update_bot(&bot.id, Some("Again"), None).unwrap();
        assert_eq!(
            store.get_room(&direct.id).unwrap().unwrap().title,
            "Mine",
            "an owner-titled direct Room is left alone"
        );
    }

    #[test]
    fn deleting_a_bot_takes_its_direct_room_once_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Solo", &["pi".into()]).unwrap();
        let (direct, _) = store.ensure_direct_room(&bot.id).unwrap();
        store
            .append(
                &direct.id,
                crate::core::AppendRequest {
                    author: "owner",
                    content: "\"hi\"",
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let refused = store.delete_bot(&bot.id, false).unwrap_err().to_string();
        assert!(refused.contains("direct Room"), "{refused}");
        store.delete_bot(&bot.id, true).unwrap();
        assert!(store.get_room(&direct.id).unwrap().is_none());
        assert!(store.list_bots().unwrap().is_empty());
    }
}
