//! Direct Store read projection for `room_detail` and the Copy room link recipe.
use crate::agent_discovery::cli_badge_label;
use crate::blocked_panels::blocked_panels_nonblocking;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tearoom::collab::bot_home::extract_purpose;
use tearoom::collab::panel_name;
use tearoom::collab::progress::{needs_you_reasons, project_asks, project_progress};
use tearoom::store::dispatch_db::DeliveryState;
use tearoom::store::Store;

pub(crate) fn cached_store(root: &Path) -> Result<Store> {
    static CACHE: OnceLock<Mutex<Option<(PathBuf, u64, Store)>>> = OnceLock::new();
    let ino = db_inode(&root.join("tearoom.sqlite"));
    let lock = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((ref r, cached_ino, ref store)) = *lock.lock().unwrap() {
        if r == root && ino != 0 && cached_ino == ino {
            return Ok(store.clone());
        }
    }
    let store = Store::open(root)?;
    let fresh_ino = db_inode(&root.join("tearoom.sqlite"));
    *lock.lock().unwrap() = Some((root.to_path_buf(), fresh_ino, store.clone()));
    Ok(store)
}

#[cfg(unix)]
fn db_inode(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).map(|m| m.ino()).unwrap_or(0)
}
#[cfg(not(unix))]
fn db_inode(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

pub(super) fn room_detail_impl(room_ref: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let room = store.resolve_room(room_ref)?;
    let records = store.read(&room.id, 0, None)?;
    let progress = project_progress(room.parent.is_some(), &records);
    let (open_asks, answered_asks) = project_asks(&records);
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
    // A live `blocked`/`error` panel is read from the non-blocking cache; the
    // roster pills show the fresh per-panel status.
    let live_blocked = blocked_panels_nonblocking();
    let blocked_panel = room.roster.iter().any(|bot_id| {
        panel_name(store.root(), &room.id, bot_id).is_ok_and(|panel| live_blocked.contains(&panel))
    });

    Ok(json!({
        "id": room.id,
        "number": room.number,
        "title": room.title,
        "kind": room.kind,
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
        "openAsks": open_asks,
        "answeredAsks": answered_asks,
        "needsYou": needs_you_reasons(&records, blocked_panel, !unresolved.is_empty()),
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
tearoom room show --room '#{number}'\n\
tearoom read --room '#{number}'\n\
tearoom bot list\n\
tearoom send --room '#{number}' --to @<bot> --text \"...\""
    )
}
