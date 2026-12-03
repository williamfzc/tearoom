//! Single-workspace snapshot for the desktop rail, Bot Status pages, and projects.
use crate::agent_discovery::cli_badge_label;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tearoom::collab::bot_home::extract_purpose;
use tearoom::collab::progress::{project_owner_ask, project_progress, ProgressStage};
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

    let mut task_cards = Vec::new();
    let mut bot_tasks: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut project_owner_asks: BTreeMap<String, Option<u64>> = BTreeMap::new();
    for r in &rooms {
        let records = records_by_room.remove(&r.id).unwrap_or_default();
        let owner_ask_seq = project_owner_ask(&records);
        if r.parent.is_none() {
            project_owner_asks.insert(r.id.clone(), owner_ask_seq);
            continue;
        }
        let prog = project_progress(true, &records);
        let stage = prog
            .as_ref()
            .map(|p| p.stage)
            .unwrap_or(ProgressStage::Todo);
        let updated_at = records
            .last()
            .map(|rec| rec.at.as_str())
            .unwrap_or(&r.created);
        let mut any_bot_needs_you = false;
        for bot_id in &r.roster {
            let panel = panel_name(store.root(), &r.id, bot_id)?;
            let bot_needs_you = live_blocked.contains(&panel)
                || unknown_by_room_bot.contains(&(r.id.clone(), bot_id.clone()));
            if bot_needs_you {
                any_bot_needs_you = true;
            }
            let card = task_card_json(
                r,
                &room_titles,
                stage,
                prog.as_ref(),
                owner_ask_seq,
                bot_needs_you || owner_ask_seq.is_some(),
                updated_at,
            );
            bot_tasks.entry(bot_id.clone()).or_default().push(card);
        }
        task_cards.push(task_card_json(
            r,
            &room_titles,
            stage,
            prog.as_ref(),
            owner_ask_seq,
            any_bot_needs_you || owner_ask_seq.is_some(),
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
                .filter(|t| !is_history_stage(t["progress"].as_str()))
                .count();
            let needs_you_count = tasks.iter().filter(|t| t["needsYou"] == true).count();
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
            let owner_ask_seq = project_owner_asks.get(&p.id).copied().flatten();
            let needs_you_count = active.iter().filter(|t| t["needsYou"] == true).count();
            json!({
                "id": p.id,
                "number": p.number,
                "title": p.title,
                "tags": p.tags,
                "roster": p.roster,
                "coordinator": p.coordinator,
                "ownerAskSeq": owner_ask_seq,
                "needsYou": owner_ask_seq.is_some() || needs_you_count > 0,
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

fn task_card_json(
    r: &tearoom::core::Room,
    titles: &BTreeMap<String, String>,
    stage: ProgressStage,
    prog: Option<&tearoom::collab::progress::RoomProgress>,
    owner_ask_seq: Option<u64>,
    needs_you: bool,
    updated_at: &str,
) -> Value {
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
        "ownerAskSeq": owner_ask_seq,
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

struct BlockedCache {
    panels: BTreeSet<String>,
    refreshed_at: Option<Instant>,
    refreshing: bool,
}

fn blocked_panels_nonblocking() -> BTreeSet<String> {
    static CACHE: OnceLock<Mutex<BlockedCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(BlockedCache {
            panels: BTreeSet::new(),
            refreshed_at: None,
            refreshing: false,
        })
    });
    let (snapshot, should_spawn) = {
        let mut guard = cache.lock().unwrap();
        let stale = guard
            .refreshed_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        let spawn = stale && !guard.refreshing;
        if spawn {
            guard.refreshing = true;
        }
        (guard.panels.clone(), spawn)
    };
    if should_spawn {
        std::thread::spawn(move || {
            let fresh = fetch_blocked_panels();
            let mut guard = cache.lock().unwrap();
            guard.panels = fresh;
            guard.refreshed_at = Some(Instant::now());
            guard.refreshing = false;
        });
    }
    snapshot
}

fn fetch_blocked_panels() -> BTreeSet<String> {
    let Ok(client) = HcClient::from_env() else {
        return BTreeSet::new();
    };
    let Ok(listed) = client.call_existing(
        "terminal.list",
        json!({"all": false}),
        Duration::from_millis(800),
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
