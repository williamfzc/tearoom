//! Guarded Room deletion (`tearoom room delete --room <room> [--confirm]`).
use super::{open_store, parse, print_json};
use crate::collab::panel_name;
use anyhow::{bail, Result};
use serde_json::json;

pub(super) fn delete_room_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["room"], &["confirm"])?;
    if args.help("Usage: tearoom room delete --room <room> [--confirm]") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let confirm = args.switches.contains("confirm");
    let store = open_store()?;
    let preview = store.delete_room(room_ref, confirm)?;
    if !confirm {
        bail!(
            "deleting room {:?} ({}) removes {} record(s) and {} permanently; repeat with --confirm",
            preview.room.title,
            preview.room.id,
            preview.record_count,
            preview.files_dir.display()
        );
    }
    for bot_id in &preview.room.roster {
        if let Ok(panel) = panel_name(store.root(), &preview.room.id, bot_id) {
            eprintln!(
                "if Bot {bot_id} panel {panel} is still running, stop it with: tearoom hc kill {panel}"
            );
        }
    }
    print_json(&json!({
        "id": preview.room.id,
        "title": preview.room.title,
        "deleted": true,
        "records": preview.record_count,
    }))
}
