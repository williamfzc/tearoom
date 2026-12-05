//! Single-workspace snapshot for the desktop rail, Bot pages, and projects.
//!
//! Project and task Rooms become `projects` and per-Bot `tasks`; a Bot's
//! direct Room is reported on that Bot and never as a project or task.
use crate::agent_discovery::cli_badge_label;
use crate::blocked_panels::blocked_panels_nonblocking;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use tearoom::collab::bot_home::extract_purpose;
use tearoom::collab::panel_name;
use tearoom::collab::progress::{
    needs_you_reasons, project_open_asks, project_owner_ask, project_progress, NeedsYou,
    ProgressStage,
};
use tearoom::core::RoomKind;
use tearoom::store::dispatch_db::DeliveryState;
use tearoom::store::Store;

#[tauri::command]
pub async fn workspace_snapshot() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| snapshot_json().map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| format!("workspace snapshot failed: {e}"))?
}

pub(crate) fn snapshot_json() -> Result<Value> {
    let root = Store::workspace_root()?;
    if !root.join("tearoom.sqlite").is_file() && !root.join("store.json").exists() {
        return Ok(json!({
            "initialized": false,
            "home": root.display().to_string(),
            "workspaceTags": [],
            "bots": [],
            "projects": [],
        }));
    }
    let store = crate::room_commands::cached_store(&root)?;
    let bots = store.list_bots()?;
    let rooms = store.list_rooms(&Default::default())?;
    let deliveries = store.list_deliveries(None)?;
    let workspace_tags = store.list_workspace_tags()?;
    let mut records_by_room = store.read_all_records()?;
    let live_blocked = blocked_panels_nonblocking();

    let mut unknown_by_room_bot: BTreeSet<(String, String)> = BTreeSet::new();
    for d in deliveries {
        if d.state == DeliveryState::Unknown {
            unknown_by_room_bot.insert((d.room_id, d.bot_id));
        }
    }

    let mut room_titles = BTreeMap::new();
    for r in &rooms {
        room_titles.insert(r.id.clone(), r.title.clone());
    }

    let mut direct_rooms: BTreeMap<String, Value> = BTreeMap::new();
    let mut task_cards = Vec::new();
    let mut bot_tasks: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    // Project Room's own latest ask and Needs-you reasons, by Room id.
    let mut project_needs: BTreeMap<String, (Option<u64>, Vec<NeedsYou>)> = BTreeMap::new();
    for r in &rooms {
        let records = records_by_room.remove(&r.id).unwrap_or_default();
        if r.kind == RoomKind::Direct {
            if let Some(bot_id) = r.roster.first() {
                direct_rooms.insert(bot_id.clone(), json!({ "id": r.id, "number": r.number }));
            }
        } else if r.parent.is_none() {
            project_needs.insert(
                r.id.clone(),
                (
                    project_owner_ask(&records),
                    needs_you_reasons(&records, false, false),
                ),
            );
        } else {
            let updated_at = records
                .last()
                .map(|rec| rec.at.as_str())
                .unwrap_or(&r.created);
            let mut any_bot_blocked = false;
            let mut any_bot_unknown = false;
            for bot_id in &r.roster {
                let panel = panel_name(store.root(), &r.id, bot_id)?;
                let blocked = live_blocked.contains(&panel);
                let unknown = unknown_by_room_bot.contains(&(r.id.clone(), bot_id.clone()));
                any_bot_blocked |= blocked;
                any_bot_unknown |= unknown;
                let card = task_card_json(
                    r,
                    &room_titles,
                    &records,
                    needs_you_reasons(&records, blocked, unknown),
                    updated_at,
                );
                bot_tasks.entry(bot_id.clone()).or_default().push(card);
            }
            task_cards.push(task_card_json(
                r,
                &room_titles,
                &records,
                needs_you_reasons(&records, any_bot_blocked, any_bot_unknown),
                updated_at,
            ));
        }
    }

    let bot_json: Vec<Value> = bots
        .iter()
        .map(|b| {
            let home = store.bot_home_dir(&b.id);
            let tasks = bot_tasks.remove(&b.id).unwrap_or_default();
            let active_count = tasks
                .iter()
                .filter(|t| !is_history_stage(t["progress"].as_str()))
                .count();
            let needs_you_count = tasks.iter().filter(|t| needs_you(t)).count();
            json!({
                "id": b.id,
                "name": b.name,
                "command": b.command,
                "cliBadge": cli_badge_label(&b.command),
                "home": home.display().to_string(),
                "purpose": extract_purpose(&home),
                "activeCount": active_count,
                "needsYouCount": needs_you_count,
                "tasks": tasks,
                "directRoom": direct_rooms.get(&b.id).cloned().unwrap_or(Value::Null),
            })
        })
        .collect();

    let projects: Vec<Value> = rooms
        .iter()
        .filter(|r| r.parent.is_none() && r.kind == RoomKind::Project)
        .map(|p| {
            let children: Vec<&Value> = task_cards
                .iter()
                .filter(|t| t["parentId"].as_str() == Some(p.id.as_str()))
                .collect();
            let mut active: Vec<Value> = children
                .iter()
                .filter(|t| !is_history_stage(t["progress"].as_str()))
                .map(|t| (*t).clone())
                .collect();
            let mut history: Vec<Value> = children
                .iter()
                .filter(|t| is_history_stage(t["progress"].as_str()))
                .map(|t| (*t).clone())
                .collect();
            active.sort_by(|a, b| {
                task_rank(a)
                    .cmp(&task_rank(b))
                    .then_with(|| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()))
            });
            history.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
            let needs_you_count = active.iter().filter(|t| needs_you(t)).count();
            json!({
                "id": p.id,
                "number": p.number,
                "title": p.title,
                "tags": p.tags,
                "roster": p.roster,
                "coordinator": p.coordinator,
                "ownerAskSeq": project_needs.get(&p.id).and_then(|n| n.0),
                "needsYou": project_needs.get(&p.id).map(|n| n.1.clone()).unwrap_or_default(),
                "created": p.created,
                "counts": {
                    "needsYou": needs_you_count,
                    "inProgress": active.iter().filter(|t| t["progress"] == "in_progress").count(),
                    "waiting": active.iter().filter(|t| t["progress"] == "waiting").count(),
                    "todo": active.iter().filter(|t| t["progress"] == "todo").count(),
                    "delivered": history.iter().filter(|t| t["progress"] == "delivered").count(),
                    "canceled": history.iter().filter(|t| t["progress"] == "canceled").count(),
                },
                "active": active,
                "history": history,
            })
        })
        .collect();

    Ok(json!({
        "initialized": true,
        "home": store.root().display().to_string(),
        "workspaceTags": workspace_tags,
        "bots": bot_json,
        "projects": projects,
    }))
}

fn is_history_stage(progress: Option<&str>) -> bool {
    matches!(progress, Some("delivered" | "canceled"))
}

fn needs_you(task: &Value) -> bool {
    task["needsYou"]
        .as_array()
        .is_some_and(|reasons| !reasons.is_empty())
}

fn task_card_json(
    r: &tearoom::core::Room,
    titles: &BTreeMap<String, String>,
    records: &[tearoom::core::Record],
    needs_you: Vec<NeedsYou>,
    updated_at: &str,
) -> Value {
    let prog = project_progress(true, records, &r.roster);
    let prog = prog.as_ref();
    let stage = prog.map(|p| p.stage).unwrap_or(ProgressStage::Todo);
    let parent_title = r.parent.as_deref().and_then(|pid| titles.get(pid)).cloned();
    json!({
        "id": r.id,
        "number": r.number,
        "title": r.title,
        "parentId": r.parent,
        "parentTitle": parent_title,
        "tags": r.tags,
        "roster": r.roster,
        "progress": stage.as_str(),
        "waitingOn": prog.and_then(|p| p.waiting_on.clone()),
        "outcome": prog.and_then(|p| p.outcome_text.clone()),
        "deliverySeq": prog.and_then(|p| p.delivery_seq),
        "askText": project_open_asks(records).last().map(|ask| ask.text.clone()),
        "needsYou": needs_you,
        "updatedAt": updated_at,
    })
}

fn task_rank(task: &Value) -> u8 {
    if needs_you(task) {
        return 0;
    }
    match task["progress"].as_str() {
        Some("in_progress") => 1,
        Some("waiting") => 2,
        Some("todo") => 3,
        _ => 4,
    }
}
