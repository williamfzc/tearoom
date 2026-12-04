//! Room lifecycle, monotonic numbers, tags, roster/coordinator updates, and parent guards.
#[path = "rooms_query.rs"]
mod query;

use super::bots::resolve_bot_tx;
use super::Store;
use crate::core::{generate_id, normalize_tag, valid_id, Room, RoomKind, MAX_ROOM_DEPTH};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

pub(crate) use query::{direct_room_tx, resolve_room_tx};
pub use query::{DeletePreview, RoomFilter};

#[derive(Default, Clone, Debug)]
pub struct RoomUpdate<'a> {
    pub title: Option<&'a str>,
    pub add_bots: &'a [String],
    pub remove_bots: &'a [String],
    pub coordinator: Option<&'a str>,
    pub add_tags: &'a [String],
    pub remove_tags: &'a [String],
}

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
        raw_tags: &[String],
    ) -> Result<Room> {
        let title = title.trim();
        if title.is_empty() {
            bail!("--title is required");
        }
        if roster_refs.is_empty() {
            bail!("a Room must have at least one Bot on its roster");
        }
        let tags = normalize_tags(raw_tags)?;
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent = match parent_ref.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => {
                let p_room = resolve_room_tx(&tx, p)?;
                if p_room.kind == RoomKind::Direct {
                    bail!("a direct Room cannot have child Rooms; pass a project Room as --parent");
                }
                check_parent_depth(&tx, &p_room.id)?;
                Some(p_room.id)
            }
            None => None,
        };
        let roster = resolve_unique_bots(&tx, roster_refs)?;
        let coordinator = resolve_coordinator(&tx, &roster, coordinator_ref)?;
        let mut room = insert_room_tx(&tx, title, RoomKind::Project, parent, coordinator)?;
        write_roster(&tx, &room.id, &roster)?;
        write_tags(&tx, &room.id, &tags)?;
        tx.commit()?;
        room.roster = roster;
        room.tags = tags;
        Ok(room)
    }

    /// The one direct Room a Bot holds with the owner, created on first use.
    /// Returns the Room and whether this call created it.
    pub fn ensure_direct_room(&self, bot_ref: &str) -> Result<(Room, bool)> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        if let Some(room) = query::direct_room_tx(&tx, &bot.id)? {
            return Ok((room, false));
        }
        let mut room = insert_room_tx(&tx, &bot.name, RoomKind::Direct, None, None)?;
        write_roster(&tx, &room.id, std::slice::from_ref(&bot.id))?;
        tx.commit()?;
        room.roster = vec![bot.id];
        Ok((room, true))
    }

    pub fn update_room(&self, room_ref: &str, patch: &RoomUpdate<'_>) -> Result<Room> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut room = resolve_room_tx(&tx, room_ref)?;
        if room.kind == RoomKind::Direct
            && (!patch.add_bots.is_empty()
                || !patch.remove_bots.is_empty()
                || patch.coordinator.is_some()
                || !patch.add_tags.is_empty()
                || !patch.remove_tags.is_empty())
        {
            bail!("a direct Room keeps exactly its Bot and carries no tags; --add-bot, --remove-bot, --coordinator, --add-tag, and --remove-tag do not apply");
        }
        if let Some(raw_title) = patch.title {
            let title = raw_title.trim();
            if title.is_empty() {
                bail!("--title cannot be empty");
            }
            room.title = title.to_owned();
        }
        let add_ids = resolve_unique_bots(&tx, patch.add_bots)?;
        let remove_ids = resolve_unique_bots(&tx, patch.remove_bots)?;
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
        if let Some(raw) = patch.coordinator {
            let trimmed = raw.trim();
            room.coordinator = if trimmed.is_empty() {
                None
            } else {
                resolve_coordinator(&tx, &room.roster, Some(trimmed))?
            };
        } else if let Some(coord) = &room.coordinator {
            if !room.roster.contains(coord) {
                bail!("cannot remove coordinator {coord:?} from roster without clearing --coordinator \"\"");
            }
        }
        let mut tag_set: BTreeSet<String> = room.tags.iter().cloned().collect();
        for t in normalize_tags(patch.add_tags)? {
            tag_set.insert(t);
        }
        for t in normalize_tags(patch.remove_tags)? {
            tag_set.remove(&t);
        }
        room.tags = tag_set.into_iter().collect();

        tx.execute(
            "UPDATE rooms SET title = ?1, coordinator = ?2 WHERE id = ?3",
            params![room.title, room.coordinator, room.id],
        )?;
        write_roster(&tx, &room.id, &room.roster)?;
        write_tags(&tx, &room.id, &room.tags)?;
        tx.commit()?;
        Ok(room)
    }
}

/// Insert a Room row and return it with an empty roster and tag list.
fn insert_room_tx(
    conn: &Connection,
    title: &str,
    kind: RoomKind,
    parent: Option<String>,
    coordinator: Option<String>,
) -> Result<Room> {
    let number: u64 = conn.query_row(
        "INSERT INTO counters (name, value) VALUES ('room_number', 1)
         ON CONFLICT(name) DO UPDATE SET value = value + 1
         RETURNING value",
        [],
        |r| r.get::<_, i64>(0).map(|n| n as u64),
    )?;
    let mut id = generate_id(title, "room");
    while !valid_id(&id) || room_exists(conn, &id)? {
        id = generate_id(title, "room");
    }
    let created = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO rooms (id, number, title, kind, parent, coordinator, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, number as i64, title, kind.as_str(), parent, coordinator, created],
    )?;
    Ok(Room {
        id,
        number,
        title: title.to_owned(),
        kind,
        parent,
        coordinator,
        roster: Vec::new(),
        tags: Vec::new(),
        created,
    })
}

fn resolve_coordinator(
    conn: &Connection,
    roster: &[String],
    coord_ref: Option<&str>,
) -> Result<Option<String>> {
    match coord_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(c) => {
            let bot = resolve_bot_tx(conn, c)?;
            if !roster.contains(&bot.id) {
                bail!("coordinator {:?} must be on the Room roster", bot.name);
            }
            Ok(Some(bot.id))
        }
        None => Ok(None),
    }
}

fn normalize_tags(raw: &[String]) -> Result<Vec<String>> {
    let mut set = BTreeSet::new();
    for item in raw {
        set.insert(normalize_tag(item)?);
    }
    Ok(set.into_iter().collect())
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

fn write_tags(conn: &Connection, room_id: &str, tags: &[String]) -> Result<()> {
    conn.execute("DELETE FROM room_tags WHERE room_id = ?1", params![room_id])?;
    for tag in tags {
        conn.execute(
            "INSERT INTO room_tags (room_id, tag) VALUES (?1, ?2)",
            params![room_id, tag],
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

#[cfg(test)]
mod tests {
    use super::*;

    fn new_bot(store: &Store, name: &str) -> crate::core::Bot {
        store.create_bot(name, &["pi".into()]).unwrap()
    }

    fn numbers(rooms: &[Room]) -> Vec<u64> {
        rooms.iter().map(|r| r.number).collect()
    }

    #[test]
    fn a_bot_has_at_most_one_direct_room() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = new_bot(&store, "builder");
        let (first, created) = store.ensure_direct_room(&bot.id).unwrap();
        assert!(created);
        assert_eq!(first.kind, RoomKind::Direct);
        assert_eq!(first.roster, [bot.id.as_str()]);
        assert_eq!(first.parent, None);
        assert_eq!(first.title, "builder");
        let (again, created_again) = store.ensure_direct_room("builder").unwrap();
        assert!(!created_again);
        assert_eq!(again, first);
    }

    #[test]
    fn a_direct_room_is_no_parent_and_keeps_its_bot() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = new_bot(&store, "builder");
        let (direct, _) = store.ensure_direct_room(&bot.id).unwrap();
        let project = store
            .create_room("Proj", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();

        let child = store.create_room(
            "Child",
            Some(&direct.id),
            std::slice::from_ref(&bot.id),
            None,
            &[],
        );
        assert!(child
            .unwrap_err()
            .to_string()
            .contains("cannot have child Rooms"));
        let other = new_bot(&store, "reviewer");
        assert!(store
            .update_room(
                &direct.id,
                &RoomUpdate {
                    add_bots: std::slice::from_ref(&other.id),
                    ..Default::default()
                }
            )
            .is_err());
        let renamed = store
            .update_room(
                &direct.id,
                &RoomUpdate {
                    title: Some("Renamed"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(renamed.title, "Renamed");

        let top = store
            .list_rooms(&RoomFilter {
                top_level: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(numbers(&top), [project.number]);
        let all = store.list_rooms(&Default::default()).unwrap();
        assert_eq!(numbers(&all), [direct.number, project.number]);
        assert_eq!(all[1].kind, RoomKind::Project);
    }
}
