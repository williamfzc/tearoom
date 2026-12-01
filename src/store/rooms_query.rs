//! Room lookups, filtered listings, and guarded Room deletion.
use crate::core::Room;
use crate::store::bots::resolve_bot_tx;
use crate::store::Store;
use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::fs;
use std::path::PathBuf;

#[derive(Default, Clone, Debug)]
pub struct RoomFilter {
    pub parent: Option<String>,
    pub top_level: bool,
    pub bot: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DeletePreview {
    pub room: Room,
    pub record_count: u64,
    pub files_dir: PathBuf,
}

impl Store {
    pub fn get_room(&self, room_id: &str) -> Result<Option<Room>> {
        let conn = self.conn()?;
        let Some(mut room) = conn
            .query_row(
                "SELECT id, title, parent, coordinator, created FROM rooms WHERE id = ?1",
                params![room_id],
                read_room_row,
            )
            .optional()?
        else {
            return Ok(None);
        };
        room.roster = load_roster(&conn, &room.id)?;
        Ok(Some(room))
    }

    pub fn resolve_room(&self, room_ref: &str) -> Result<Room> {
        let conn = self.conn()?;
        resolve_room_tx(&conn, room_ref)
    }

    pub fn list_rooms(&self, filter: &RoomFilter) -> Result<Vec<Room>> {
        let conn = self.conn()?;
        let parent_id = match &filter.parent {
            Some(p) => Some(resolve_room_tx(&conn, p)?.id),
            None => None,
        };
        let bot_id = match &filter.bot {
            Some(b) => Some(resolve_bot_tx(&conn, b)?.id),
            None => None,
        };
        let mut stmt = conn.prepare(
            "SELECT r.id, r.title, r.parent, r.coordinator, r.created FROM rooms r \
             WHERE (?1 IS NULL OR r.parent = ?1) \
               AND (?2 = 0 OR r.parent IS NULL) \
               AND (?3 IS NULL OR EXISTS (SELECT 1 FROM room_bots rb WHERE rb.room_id = r.id AND rb.bot_id = ?3)) \
             ORDER BY r.created ASC, r.id ASC",
        )?;
        let rows = stmt.query_map(
            params![parent_id, i64::from(filter.top_level), bot_id],
            read_room_row,
        )?;
        let mut rooms = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        for room in &mut rooms {
            room.roster = load_roster(&conn, &room.id)?;
        }
        Ok(rooms)
    }

    pub fn delete_room(&self, room_ref: &str, confirm: bool) -> Result<DeletePreview> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let room = resolve_room_tx(&tx, room_ref)?;
        let children: i64 = tx.query_row(
            "SELECT COUNT(*) FROM rooms WHERE parent = ?1",
            params![room.id],
            |r| r.get(0),
        )?;
        if children > 0 {
            bail!(
                "room {:?} ({}) still has {children} child Room(s)",
                room.title,
                room.id
            );
        }
        let unresolved: i64 = tx.query_row(
            "SELECT COUNT(*) FROM deliveries WHERE room_id = ?1 AND state IN ('pending','submitting','submitted','unknown')",
            params![room.id],
            |r| r.get(0),
        )?;
        if unresolved > 0 {
            bail!(
                "room {:?} ({}) has {unresolved} unresolved delivery item(s); resolve them first",
                room.title,
                room.id
            );
        }
        let record_count: u64 = tx.query_row(
            "SELECT COUNT(*) FROM records WHERE room_id = ?1",
            params![room.id],
            |r| r.get::<_, i64>(0).map(|n| n as u64),
        )?;
        let preview = DeletePreview {
            files_dir: self.root.join("rooms").join(&room.id),
            room,
            record_count,
        };
        if confirm {
            tx.execute("DELETE FROM rooms WHERE id = ?1", params![preview.room.id])?;
            tx.commit()?;
            if preview.files_dir.exists() {
                fs::remove_dir_all(&preview.files_dir)?;
            }
        }
        Ok(preview)
    }
}

pub(crate) fn resolve_room_tx(conn: &Connection, room_ref: &str) -> Result<Room> {
    let key = room_ref.trim();
    if key.is_empty() {
        bail!("room reference is required");
    }
    if let Some(mut room) = conn
        .query_row(
            "SELECT id, title, parent, coordinator, created FROM rooms WHERE id = ?1",
            params![key],
            read_room_row,
        )
        .optional()?
    {
        room.roster = load_roster(conn, &room.id)?;
        return Ok(room);
    }
    let mut stmt = conn.prepare(
        "SELECT id, title, parent, coordinator, created FROM rooms WHERE title = ?1 ORDER BY created ASC",
    )?;
    let mut matches = stmt
        .query_map(params![key], read_room_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    match matches.len() {
        0 => bail!("unknown room {room_ref:?}"),
        1 => {
            let mut room = matches.remove(0);
            room.roster = load_roster(conn, &room.id)?;
            Ok(room)
        }
        _ => {
            let ids: Vec<_> = matches.iter().map(|r| r.id.as_str()).collect();
            bail!(
                "ambiguous room title {room_ref:?}; specify id: {}",
                ids.join(", ")
            )
        }
    }
}

pub(crate) fn load_roster(conn: &Connection, room_id: &str) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT bot_id FROM room_bots WHERE room_id = ?1 ORDER BY position ASC")?;
    let rows = stmt.query_map(params![room_id], |r| r.get(0))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub(crate) fn read_room_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Room> {
    Ok(Room {
        id: row.get(0)?,
        title: row.get(1)?,
        parent: row.get(2)?,
        roster: Vec::new(),
        coordinator: row.get(3)?,
        created: row.get(4)?,
    })
}
