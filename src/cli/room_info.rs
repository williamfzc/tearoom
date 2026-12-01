//! Room inspection and title editing: `room update`, `room list`, `room show`.
use super::{open_store, parse, print_json};
use crate::collab::progress::project_progress;
use crate::core::Room;
use crate::store::rooms::RoomFilter;
use crate::store::Store;
use anyhow::{bail, Result};
use serde_json::json;

pub(super) fn update_room_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["room", "title"], &[])?;
    if args.help("Usage: tearoom room update --room <room> --title <new-title>") {
        return Ok(());
    }
    args.no_positional()?;
    let room = args.get("room").trim();
    let title = args.get("title").trim();
    if room.is_empty() || title.is_empty() {
        bail!("--room and --title are required");
    }
    let store = open_store()?;
    let updated = store.update_room(room, title)?;
    print_json(&updated)
}

pub(super) fn list_rooms_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["parent", "bot"], &["top-level"])?;
    if args.help("Usage: tearoom room list [--parent <room> | --top-level] [--bot <bot>]") {
        return Ok(());
    }
    args.no_positional()?;
    let parent = args.values.get("parent").cloned();
    let top_level = args.switches.contains("top-level");
    if parent.is_some() && top_level {
        bail!("--parent and --top-level cannot be combined");
    }
    let filter = RoomFilter {
        parent,
        top_level,
        bot: args.values.get("bot").cloned(),
    };
    let store = open_store()?;
    for room in store.list_rooms(&filter)? {
        print_json(&room_summary_json(&store, &room)?)?;
    }
    Ok(())
}

pub(super) fn show_room_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["room"], &[])?;
    if args.help("Usage: tearoom room show --room <room>") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let store = open_store()?;
    let room = store.resolve_room(room_ref)?;
    print_json(&room_summary_json(&store, &room)?)
}

fn room_summary_json(store: &Store, room: &Room) -> Result<serde_json::Value> {
    let records = store.read(&room.id, 0, None)?;
    let progress = project_progress(room.parent.is_some(), &records);
    let mut val = json!({
        "id": room.id,
        "title": room.title,
        "parent": room.parent,
        "roster": room.roster,
        "coordinator": room.coordinator,
        "files": store.room_files_dir(&room.id).display().to_string(),
        "created": room.created,
    });
    if let Some(p) = progress {
        val["progress"] = json!(p.stage.as_str());
        if let Some(waiting_on) = p.waiting_on {
            val["waiting_on"] = json!(waiting_on);
        }
        if let Some(outcome) = p.outcome_text {
            val["outcome"] = json!(outcome);
        }
        if let Some(seq) = p.delivery_seq {
            val["delivery_seq"] = json!(seq);
        }
    }
    Ok(val)
}
