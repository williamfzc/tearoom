//! Room lifecycle, roster/coordinator updates, and parent cycle/depth guards.
#[path = "rooms_query.rs"]
mod query;

use super::bots::resolve_bot_tx;
use super::Store;
use crate::core::{generate_id, valid_id, Room, MAX_ROOM_DEPTH};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

pub(crate) use query::resolve_room_tx;
pub use query::{DeletePreview, RoomFilter};

impl Store {
    pub fn room_files_dir(&self, room_id: &str) -> PathBuf {
        self.root.join("rooms").join(room_id).join("files")
    }

    pub fn ensure_room_files_dir(&self, room_id: &str) -> Result<PathBuf> {
        let dir = self.room_files_dir(room_id);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn create_room(
        &self,
        title: &str,
        parent_ref: Option<&str>,
        roster_refs: &[String],
        coordinator_ref: Option<&str>,
    ) -> Result<Room> {
        let title = title.trim();
        if title.is_empty() {
            bail!("--title is required");
        }
        if roster_refs.is_empty() {
            bail!("a Room must have at least one Bot on its roster");
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent = match parent_ref.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => {
                let p_room = resolve_room_tx(&tx, p)?;
                check_parent_depth(&tx, &p_room.id)?;
                Some(p_room.id)
            }
            None => None,
        };
        let roster = resolve_unique_bots(&tx, roster_refs)?;
        let coordinator = match coordinator_ref.map(str::trim).filter(|s| !s.is_empty()) {
            Some(c) => {
                let bot = resolve_bot_tx(&tx, c)?;
                if !roster.contains(&bot.id) {
                    bail!("coordinator {:?} must be on the Room roster", bot.name);
                }
                Some(bot.id)
            }
            None => None,
        };
        let mut id = generate_id(title, "room");
        while !valid_id(&id) || room_exists(&tx, &id)? {
            id = generate_id(title, "room");
        }
        let created = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO rooms (id, title, parent, coordinator, created) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, title, parent, coordinator, created],
        )?;
        write_roster(&tx, &id, &roster)?;
        tx.commit()?;
        Ok(Room {
            id,
            title: title.to_owned(),
            parent,
            roster,
            coordinator,
            created,
        })
    }

    pub fn update_room(&self, room_ref: &str, new_title: &str) -> Result<Room> {
        let title = new_title.trim();
        if title.is_empty() {
            bail!("--title cannot be empty");
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut room = resolve_room_tx(&tx, room_ref)?;
        tx.execute(
            "UPDATE rooms SET title = ?1 WHERE id = ?2",
            params![title, room.id],
        )?;
        tx.commit()?;
        room.title = title.to_owned();
        Ok(room)
    }

    pub fn update_room_bots(
        &self,
        room_ref: &str,
        add_refs: &[String],
        remove_refs: &[String],
        coordinator_opt: Option<&str>,
    ) -> Result<Room> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut room = resolve_room_tx(&tx, room_ref)?;
        let add_ids = resolve_unique_bots(&tx, add_refs)?;
        let remove_ids = resolve_unique_bots(&tx, remove_refs)?;
        for id in add_ids {
            if !room.roster.contains(&id) {
                room.roster.push(id);
            }
        }
        room.roster.retain(|id| !remove_ids.contains(id));
        if room.roster.is_empty() {
            bail!(
                "cannot remove the final Bot from Room {:?}; add a replacement first",
                room.title
            );
        }
        if let Some(raw) = coordinator_opt {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                room.coordinator = None;
            } else {
                let bot = resolve_bot_tx(&tx, trimmed)?;
                if !room.roster.contains(&bot.id) {
                    bail!("coordinator {:?} must be on the Room roster", bot.name);
                }
                room.coordinator = Some(bot.id);
            }
        } else if let Some(coord) = &room.coordinator {
            if !room.roster.contains(coord) {
                bail!("cannot remove coordinator {coord:?} from roster without clearing --coordinator \"\"");
            }
        }
        tx.execute(
            "UPDATE rooms SET coordinator = ?1 WHERE id = ?2",
            params![room.coordinator, room.id],
        )?;
        write_roster(&tx, &room.id, &room.roster)?;
        tx.commit()?;
        Ok(room)
    }
}

fn resolve_unique_bots(conn: &Connection, refs: &[String]) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    for r in refs {
        let bot = resolve_bot_tx(conn, r)?;
        if seen.insert(bot.id.clone()) {
            ids.push(bot.id);
        }
    }
    Ok(ids)
}

fn check_parent_depth(conn: &Connection, parent_id: &str) -> Result<()> {
    let mut cur = Some(parent_id.to_owned());
    let mut depth = 1usize;
    let mut seen = BTreeSet::new();
    while let Some(id) = cur {
        if !seen.insert(id.clone()) {
            bail!("cyclic parent chain detected at {id:?}");
        }
        if depth >= MAX_ROOM_DEPTH {
            bail!("room nesting exceeds maximum depth of {MAX_ROOM_DEPTH}");
        }
        cur = conn
            .query_row("SELECT parent FROM rooms WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        depth += 1;
    }
    Ok(())
}

fn write_roster(conn: &Connection, room_id: &str, roster: &[String]) -> Result<()> {
    conn.execute("DELETE FROM room_bots WHERE room_id = ?1", params![room_id])?;
    for (idx, bot_id) in roster.iter().enumerate() {
        conn.execute(
            "INSERT INTO room_bots (room_id, bot_id, position) VALUES (?1, ?2, ?3)",
            params![room_id, bot_id, idx as i64],
        )?;
    }
    Ok(())
}

fn room_exists(conn: &Connection, room_id: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM rooms WHERE id = ?1",
        params![room_id],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}
