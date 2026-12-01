//! Single-workspace snapshot for the desktop rail, Bot Status pages, and projects.
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tearoom::collab::bot_home::extract_purpose;
use tearoom::collab::progress::{project_progress, ProgressStage};
use tearoom::collab::{panel_name, terminal_report};
use tearoom::hc::HcClient;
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
            "bots": [],
            "projects": [],
        }));
    }
    let store = Store::open(&root)?;
    let bots = store.list_bots()?;
    let rooms = store.list_rooms(&Default::default())?;
    let deliveries = store.list_deliveries(None)?;
    let live_blocked = blocked_panels();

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

    let mut task_cards = Vec::new();
    let mut bot_tasks: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for r in &rooms {
        if r.parent.is_none() {
            continue;
        }
        let records = store.read(&r.id, 0, None)?;
        let prog = project_progress(true, &records);
        let stage = prog
            .as_ref()
            .map(|p| p.stage)
            .unwrap_or(ProgressStage::Todo);
        let updated_at = records
            .last()
            .map(|rec| rec.at.as_str())
            .unwrap_or(&r.created);
        let mut needs_you = false;
        for bot_id in &r.roster {
            let panel = panel_name(store.root(), &r.id, bot_id)?;
            let bot_needs_you = live_blocked.contains(&panel)
                || unknown_by_room_bot.contains(&(r.id.clone(), bot_id.clone()));
            if bot_needs_you {
                needs_you = true;
            }
            let card = task_card_json(
                r,
                &room_titles,
                stage,
                prog.as_ref(),
                bot_needs_you,
                updated_at,
            );
            bot_tasks.entry(bot_id.clone()).or_default().push(card);
        }
        task_cards.push(task_card_json(
            r,
            &room_titles,
            stage,
            prog.as_ref(),
            needs_you,
            updated_at,
        ));
    }

    let bot_json: Vec<Value> = bots
        .iter()
        .map(|b| {
            let home = store.bot_home_dir(&b.id);
            let tasks = bot_tasks.remove(&b.id).unwrap_or_default();
            let active_count = tasks
                .iter()
                .filter(|t| t["progress"] != "delivered")
                .count();
            let needs_you_count = tasks.iter().filter(|t| t["needsYou"] == true).count();
            json!({
                "id": b.id,
                "name": b.name,
                "command": b.command,
                "home": home.display().to_string(),
                "purpose": extract_purpose(&home),
                "activeCount": active_count,
                "needsYouCount": needs_you_count,
                "tasks": tasks,
            })
        })
        .collect();

    let projects: Vec<Value> = rooms
        .iter()
        .filter(|r| r.parent.is_none())
        .map(|p| {
            let children: Vec<&Value> = task_cards
                .iter()
                .filter(|t| t["parentId"].as_str() == Some(p.id.as_str()))
                .collect();
            let mut active: Vec<Value> = children
                .iter()
                .filter(|t| t["progress"] != "delivered")
                .map(|t| (*t).clone())
                .collect();
            let mut history: Vec<Value> = children
                .iter()
                .filter(|t| t["progress"] == "delivered")
                .map(|t| (*t).clone())
                .collect();
            active.sort_by(|a, b| {
                task_rank(a)
                    .cmp(&task_rank(b))
                    .then_with(|| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()))
            });
            history.sort_by(|a, b| b["updatedAt"].as_str().cmp(&a["updatedAt"].as_str()));
            json!({
                "id": p.id,
                "title": p.title,
                "roster": p.roster,
                "coordinator": p.coordinator,
                "created": p.created,
                "counts": {
                    "needsYou": active.iter().filter(|t| t["needsYou"] == true).count(),
                    "inProgress": active.iter().filter(|t| t["progress"] == "in_progress").count(),
                    "waiting": active.iter().filter(|t| t["progress"] == "waiting").count(),
                    "todo": active.iter().filter(|t| t["progress"] == "todo").count(),
                    "delivered": history.len(),
                },
                "active": active,
                "history": history,
            })
        })
        .collect();

    Ok(json!({
        "initialized": true,
        "home": store.root().display().to_string(),
        "bots": bot_json,
        "projects": projects,
    }))
}

fn task_card_json(
    r: &tearoom::core::Room,
    titles: &BTreeMap<String, String>,
    stage: ProgressStage,
    prog: Option<&tearoom::collab::progress::RoomProgress>,
    needs_you: bool,
    updated_at: &str,
) -> Value {
    let parent_title = r.parent.as_deref().and_then(|pid| titles.get(pid)).cloned();
    json!({
        "id": r.id,
        "title": r.title,
        "parentId": r.parent,
        "parentTitle": parent_title,
        "roster": r.roster,
        "progress": stage.as_str(),
        "waitingOn": prog.and_then(|p| p.waiting_on.clone()),
        "outcome": prog.and_then(|p| p.outcome_text.clone()),
        "deliverySeq": prog.and_then(|p| p.delivery_seq),
        "needsYou": needs_you,
        "updatedAt": updated_at,
    })
}

fn task_rank(task: &Value) -> u8 {
    if task["needsYou"] == true {
        return 0;
    }
    match task["progress"].as_str() {
        Some("in_progress") => 1,
        Some("waiting") => 2,
        Some("todo") => 3,
        _ => 4,
    }
}

fn blocked_panels() -> BTreeSet<String> {
    let Ok(client) = HcClient::from_env() else {
        return BTreeSet::new();
    };
    let Ok(listed) = client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_secs(2),
    ) else {
        return BTreeSet::new();
    };
    listed["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["state"] == "live")
        .filter(|t| matches!(terminal_report(t).state, Some("blocked" | "error")))
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect()
}
