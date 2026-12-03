//! Direct Store read projection for `room_detail` and the Copy room link recipe.
use crate::agent_discovery::cli_badge_label;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use tearoom::collab::bot_home::extract_purpose;
use tearoom::collab::progress::{project_owner_ask, project_progress};
use tearoom::store::dispatch_db::DeliveryState;
use tearoom::store::Store;

pub(super) fn room_detail_impl(room_ref: &str) -> Result<Value> {
    let store = Store::open_default()?;
    let room = store.resolve_room(room_ref)?;
    let records = store.read(&room.id, 0, None)?;
    let progress = project_progress(room.parent.is_some(), &records);
    let owner_ask_seq = project_owner_ask(&records);
    let workspace_tags = store.list_workspace_tags()?;
    let parent_title = match &room.parent {
        Some(pid) => store.get_room(pid)?.map(|p| p.title),
        None => None,
    };
    let bots_map: BTreeMap<String, _> = store
        .list_bots()?
        .into_iter()
        .map(|b| (b.id.clone(), b))
        .collect();
    let roster: Vec<Value> = room
        .roster
        .iter()
        .map(|id| {
            let bot = bots_map.get(id);
            let purpose = extract_purpose(&store.bot_home_dir(id));
            let cli_badge = bot.map(|b| cli_badge_label(&b.command)).unwrap_or_default();
            json!({
                "id": id,
                "name": bot.map(|b| b.name.as_str()).unwrap_or(id),
                "purpose": purpose,
                "cliBadge": cli_badge,
            })
        })
        .collect();
    let files_dir = store.room_files_dir(&room.id);
    let mut files = Vec::new();
    if files_dir.is_dir() {
        for entry in fs::read_dir(&files_dir)?.flatten() {
            files.push(entry.file_name().to_string_lossy().into_owned());
        }
        files.sort();
    }
    let unresolved: Vec<Value> = store
        .list_deliveries(Some(&room.id))?
        .into_iter()
        .filter(|d| d.state == DeliveryState::Unknown)
        .map(|d| json!({ "seq": d.seq, "botId": d.bot_id, "error": d.error }))
        .collect();
    let needs_you = owner_ask_seq.is_some() || !unresolved.is_empty();

    Ok(json!({
        "id": room.id,
        "number": room.number,
        "title": room.title,
        "parent": room.parent,
        "parentTitle": parent_title,
        "tags": room.tags,
        "workspaceTags": workspace_tags,
        "roster": roster,
        "coordinator": room.coordinator,
        "progress": progress.as_ref().map(|p| p.stage.as_str()),
        "waitingOn": progress.as_ref().and_then(|p| p.waiting_on.as_deref()),
        "deliverySeq": progress.as_ref().and_then(|p| p.delivery_seq),
        "outcome": progress.as_ref().and_then(|p| p.outcome_text.as_deref()),
        "ownerAskSeq": owner_ask_seq,
        "needsYou": needs_you,
        "filesDir": files_dir.display().to_string(),
        "files": files,
        "copyLink": copy_link_recipe(store.root(), room.number, &room.id),
        "unresolvedDeliveries": unresolved,
    }))
}

fn copy_link_recipe(root: &std::path::Path, number: u64, room_id: &str) -> String {
    let prefix = if std::env::var_os("TEAROOM_HOME").is_some_and(|v| !v.is_empty()) {
        format!(
            "export TEAROOM_HOME='{}'\n",
            root.display().to_string().replace('\'', "'\\''")
        )
    } else {
        String::new()
    };
    format!(
        "{prefix}# Room #{number} ({room_id})\n\
tearoom room show --room #{number}\n\
tearoom read --room #{number}\n\
tearoom bot list\n\
tearoom send --room #{number} --to @<bot> --text \"...\""
    )
}
