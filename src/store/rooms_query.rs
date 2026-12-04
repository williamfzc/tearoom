//! Room lookups (id, #number, unique title), filtered listings, and guarded deletion.
use crate::core::{normalize_tag, Room, RoomKind};
use crate::store::bots::resolve_bot_tx;
use crate::store::Store;
use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Default, Clone, Debug)]
pub struct RoomFilter {
    pub parent: Option<String>,
    pub top_level: bool,
    pub bot: Option<String>,
    pub tags: Vec<String>,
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
                "SELECT id, number, title, kind, parent, coordinator, created FROM rooms WHERE id = ?1",
                params![room_id],
                read_room_row,
            )
            .optional()?
        else {
            return Ok(None);
        };
        load_relations(&conn, &mut room)?;
        Ok(Some(room))
    }

    pub fn resolve_room(&self, room_ref: &str) -> Result<Room> {
        let conn = self.conn()?;
        resolve_room_tx(&conn, room_ref)
    }

    pub fn list_workspace_tags(&self) -> Result<Vec<String>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT DISTINCT tag FROM room_tags ORDER BY tag ASC")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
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
            "SELECT r.id, r.number, r.title, r.kind, r.parent, r.coordinator, r.created FROM rooms r \
             WHERE (?1 IS NULL OR r.parent = ?1) \
               AND (?2 = 0 OR (r.parent IS NULL AND r.kind = 'project')) \
               AND (?3 IS NULL OR EXISTS (SELECT 1 FROM room_bots rb WHERE rb.room_id = r.id AND rb.bot_id = ?3)) \
             ORDER BY r.created ASC, r.number ASC",
        )?;
        let rows = stmt.query_map(
            params![parent_id, i64::from(filter.top_level), bot_id],
            read_room_row,
        )?;
        let mut rooms = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        let required_tags: Vec<String> = filter
            .tags
            .iter()
            .map(|t| normalize_tag(t))
            .collect::<Result<_>>()?;
        load_all_relations(&conn, &mut rooms)?;
        if !required_tags.is_empty() {
            rooms.retain(|r| required_tags.iter().all(|t| r.tags.contains(t)));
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
                "room {:?} (#{} / {}) still has {children} child Room(s)",
                room.title,
                room.number,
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
                "room {:?} (#{} / {}) has {unresolved} unresolved delivery item(s); resolve them first",
                room.title,
                room.number,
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
            "SELECT id, number, title, kind, parent, coordinator, created FROM rooms WHERE id = ?1",
            params![key],
            read_room_row,
        )
        .optional()?
    {
        load_relations(conn, &mut room)?;
        return Ok(room);
    }
    if let Some(num) = parse_room_number(key) {
        if let Some(mut room) = conn
            .query_row(
                "SELECT id, number, title, kind, parent, coordinator, created FROM rooms WHERE number = ?1",
                params![num as i64],
                read_room_row,
            )
            .optional()?
        {
            load_relations(conn, &mut room)?;
            return Ok(room);
        }
    }
    let mut stmt = conn.prepare(
        "SELECT id, number, title, kind, parent, coordinator, created FROM rooms WHERE title = ?1 ORDER BY number ASC",
    )?;
    let mut matches = stmt
        .query_map(params![key], read_room_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    match matches.len() {
        0 => bail!("unknown room {room_ref:?}"),
        1 => {
            let mut room = matches.remove(0);
            load_relations(conn, &mut room)?;
            Ok(room)
        }
        _ => {
            let refs: Vec<_> = matches
                .iter()
                .map(|r| format!("#{} ({})", r.number, r.id))
                .collect();
            bail!(
                "ambiguous room title {room_ref:?}; specify #number or id: {}",
                refs.join(", ")
            )
        }
    }
}

fn parse_room_number(key: &str) -> Option<u64> {
    let raw = key.strip_prefix('#').unwrap_or(key);
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok().filter(|&n| n > 0)
}

fn load_relations(conn: &Connection, room: &mut Room) -> Result<()> {
    room.roster = load_roster(conn, &room.id)?;
    room.tags = load_tags(conn, &room.id)?;
    Ok(())
}

fn load_all_relations(conn: &Connection, rooms: &mut [Room]) -> Result<()> {
    if rooms.is_empty() {
        return Ok(());
    }
    let mut rosters: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rstmt =
        conn.prepare("SELECT room_id, bot_id FROM room_bots ORDER BY room_id ASC, position ASC")?;
    for row in rstmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (rid, bid) = row?;
        rosters.entry(rid).or_default().push(bid);
    }
    let mut tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut tstmt =
        conn.prepare("SELECT room_id, tag FROM room_tags ORDER BY room_id ASC, tag ASC")?;
    for row in tstmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (rid, tag) = row?;
        tags.entry(rid).or_default().push(tag);
    }
    for room in rooms {
        if let Some(r) = rosters.remove(&room.id) {
            room.roster = r;
        }
        if let Some(t) = tags.remove(&room.id) {
            room.tags = t;
        }
    }
    Ok(())
}

pub(crate) fn load_roster(conn: &Connection, room_id: &str) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT bot_id FROM room_bots WHERE room_id = ?1 ORDER BY position ASC")?;
    let rows = stmt.query_map(params![room_id], |r| r.get(0))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub(crate) fn load_tags(conn: &Connection, room_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT tag FROM room_tags WHERE room_id = ?1 ORDER BY tag ASC")?;
    let rows = stmt.query_map(params![room_id], |r| r.get(0))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

pub(crate) fn read_room_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Room> {
    Ok(Room {
        id: row.get(0)?,
        number: row.get::<_, i64>(1)? as u64,
        title: row.get(2)?,
        kind: match row.get::<_, String>(3)?.as_str() {
            "direct" => RoomKind::Direct,
            _ => RoomKind::Project,
        },
        parent: row.get(4)?,
        roster: Vec::new(),
        coordinator: row.get(5)?,
        tags: Vec::new(),
        created: row.get(6)?,
    })
}

/// The direct Room holding this Bot, when the owner has opened one.
pub(crate) fn direct_room_tx(conn: &Connection, bot_id: &str) -> Result<Option<Room>> {
    conn.query_row(
        "SELECT id, number, title, kind, parent, coordinator, created FROM rooms
         WHERE kind = 'direct' AND id IN (SELECT room_id FROM room_bots WHERE bot_id = ?1)",
        params![bot_id],
        read_room_row,
    )
    .optional()?
    .map(|mut room| {
        load_relations(conn, &mut room)?;
        Ok(room)
    })
    .transpose()
}
