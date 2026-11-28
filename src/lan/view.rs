//! The LAN face's wire projections: Room payloads shaped like the desktop
//! dashboard's (roles, last-record preview), so the phone UI consumes the
//! same JSON contracts as the desktop UI. The endpoint routing is in api.rs.
use crate::collab::Config;
use crate::core::Record;
use crate::store::Store;
use serde_json::{json, Value};

/// One Room as the dashboard renders it: labels, roster, and the last
/// record's preview for the rail.
pub(super) fn room_json(store: &Store, config: &Config, room: &crate::core::Room) -> Value {
    let roles = config
        .rooms
        .get(&room.id)
        .map(|binding| binding.roles.clone())
        .unwrap_or_default();
    let last = match store.read(&room.id, 0) {
        Ok(records) => records.last().map_or(Value::Null, last_json),
        Err(_) => Value::Null,
    };
    json!({
        "id": room.id,
        "name": room.name,
        "parent": room.parent,
        "description": room.description,
        "created": room.created,
        "roles": roles,
        "last": last,
    })
}

/// The last record as the rail shows it, with the shared preview rule from
/// [`crate::collab::preview_text`].
fn last_json(record: &Record) -> Value {
    json!({
        "author": record.author,
        "text": crate::collab::preview_text(&record.content),
        "at": record.at,
    })
}
