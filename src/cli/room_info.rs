//! Room editing, filtered listing, and inspection: `room update|list|show`.
use super::{open_store, parse, print_json};
use crate::collab::progress::{needs_you_reasons, project_owner_ask, project_progress};
use crate::collab::{panel_name, terminal_report};
use crate::core::Room;
use crate::hc::{HcClient, HcError};
use crate::mentions::parse_explicit;
use crate::store::dispatch_db::DeliveryState;
use crate::store::rooms::{RoomFilter, RoomUpdate};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::json;
use std::time::Duration;

pub(super) fn update_room_command(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &[
            "room",
            "title",
            "add-bot",
            "remove-bot",
            "coordinator",
            "add-tag",
            "remove-tag",
        ],
        &[],
    )?;
    if args.help("Usage: tearoom room update --room <room> [--title <title>] [--add-bot <bot,...>] [--remove-bot <bot,...>] [--coordinator <bot>] [--add-tag <tag>...] [--remove-tag <tag>...]") {
        return Ok(());
    }
    args.no_positional()?;
    let room = args.get("room").trim();
    if room.is_empty() {
        bail!("--room is required");
    }
    let title = args.values.get("title").map(String::as_str);
    let add_bots = parse_explicit(args.get("add-bot")).map_err(|e| anyhow!(e))?;
    let remove_bots = parse_explicit(args.get("remove-bot")).map_err(|e| anyhow!(e))?;
    let coordinator = args.values.get("coordinator").map(String::as_str);
    let add_tags = args.repeated.get("add-tag").cloned().unwrap_or_default();
    let remove_tags = args.repeated.get("remove-tag").cloned().unwrap_or_default();
    if title.is_none()
        && add_bots.is_empty()
        && remove_bots.is_empty()
        && coordinator.is_none()
        && add_tags.is_empty()
        && remove_tags.is_empty()
    {
        bail!(
            "provide --title, --add-bot, --remove-bot, --coordinator, --add-tag, or --remove-tag"
        );
    }
    let store = open_store()?;
    let updated = store.update_room(
        room,
        &RoomUpdate {
            title,
            add_bots: &add_bots,
            remove_bots: &remove_bots,
            coordinator,
            add_tags: &add_tags,
            remove_tags: &remove_tags,
        },
    )?;
    print_json(&updated)
}

pub(super) fn list_rooms_command(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &["parent", "bot", "status", "tag", "query"],
        &["top-level"],
    )?;
    if args.help("Usage: tearoom room list [--parent <room> | --top-level] [--bot <bot>] [--status <todo|in_progress|waiting|delivered|canceled|needs_you>] [--tag <tag>...] [--query <text>]") {
        return Ok(());
    }
    args.no_positional()?;
    let parent = args.values.get("parent").cloned();
    let top_level = args.switches.contains("top-level");
    if parent.is_some() && top_level {
        bail!("--parent and --top-level cannot be combined");
    }
    let status = match args.values.get("status").map(|s| s.trim()) {
        Some(s)
            if matches!(
                s,
                "todo" | "in_progress" | "waiting" | "delivered" | "canceled" | "needs_you"
            ) =>
        {
            Some(s.to_owned())
        }
        Some(other) => bail!("unknown --status {other:?}"),
        None => None,
    };
    let query = args
        .values
        .get("query")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let filter = RoomFilter {
        parent,
        top_level,
        bot: args.values.get("bot").cloned(),
        tags: args.repeated.get("tag").cloned().unwrap_or_default(),
    };
    let store = open_store()?;
    let mut records_by_room = store.read_all_records()?;
    let unknown_rooms: std::collections::BTreeSet<String> = store
        .list_deliveries(None)?
        .into_iter()
        .filter(|d| d.state == DeliveryState::Unknown)
        .map(|d| d.room_id)
        .collect();
    for room in store.list_rooms(&filter)? {
        let records = records_by_room.remove(&room.id).unwrap_or_default();
        let val = room_summary_from(
            &store,
            &room,
            &records,
            unknown_rooms.contains(&room.id),
            false,
        )?;
        if let Some(ref want) = status {
            let matches = if want == "needs_you" {
                val["needs_you"].as_array().is_some_and(|r| !r.is_empty())
            } else {
                val["progress"].as_str() == Some(want.as_str())
            };
            if !matches {
                continue;
            }
        }
        if let Some(ref q) = query {
            if !matches_query(&room, &val, q) {
                continue;
            }
        }
        print_json(&val)?;
    }
    Ok(())
}

pub(super) fn show_room_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["room"], &["observe"])?;
    if args.help("Usage: tearoom room show --room <room> [--observe]") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let store = open_store()?;
    let room = store.resolve_room(room_ref)?;
    print_json(&room_summary_json(
        &store,
        &room,
        args.switches.contains("observe"),
    )?)
}

fn matches_query(room: &Room, val: &serde_json::Value, q: &str) -> bool {
    let num_tag = format!("#{}", room.number);
    num_tag.contains(q)
        || room.id.to_ascii_lowercase().contains(q)
        || room.title.to_ascii_lowercase().contains(q)
        || room.tags.iter().any(|t| t.contains(q))
        || val["waiting_on"]
            .as_str()
            .is_some_and(|w| w.to_ascii_lowercase().contains(q))
}

fn room_summary_json(store: &Store, room: &Room, observe: bool) -> Result<serde_json::Value> {
    let records = store.read(&room.id, 0, None)?;
    let unknown_delivery = store
        .list_deliveries(Some(&room.id))?
        .into_iter()
        .any(|d| d.state == DeliveryState::Unknown);
    room_summary_from(store, room, &records, unknown_delivery, observe)
}

fn room_summary_from(
    store: &Store,
    room: &Room,
    records: &[crate::core::Record],
    unknown_delivery: bool,
    observe: bool,
) -> Result<serde_json::Value> {
    let progress = project_progress(room.parent.is_some(), records);
    let owner_ask = project_owner_ask(records);
    let panels = if observe {
        observe_panels(store, room)?
    } else {
        Vec::new()
    };
    let blocked = panels
        .iter()
        .any(|panel| matches!(panel["status"].as_str(), Some("blocked" | "error")));
    let mut val = json!({
        "id": room.id,
        "number": room.number,
        "title": room.title,
        "kind": room.kind,
        "parent": room.parent,
        "roster": room.roster,
        "coordinator": room.coordinator,
        "tags": room.tags,
        "needs_you": needs_you_reasons(records, blocked, unknown_delivery),
        "files": store.room_files_dir(&room.id).display().to_string(),
        "created": room.created,
    });
    if let Some(seq) = owner_ask {
        val["owner_ask_seq"] = json!(seq);
    }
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
    if observe {
        val["panels"] = json!(panels);
    }
    Ok(val)
}

fn observe_panels(store: &Store, room: &Room) -> Result<Vec<serde_json::Value>> {
    let client = HcClient::from_env().ok();
    let mut panels = Vec::with_capacity(room.roster.len());
    for bot_id in &room.roster {
        let name = store
            .get_bot(bot_id)?
            .map(|b| b.name)
            .unwrap_or_else(|| bot_id.clone());
        let panel = panel_name(store.root(), &room.id, bot_id)?;
        panels.push(json!({
            "id": bot_id,
            "name": name,
            "panel": panel,
            "status": observe_panel(client.as_ref(), &panel),
        }));
    }
    Ok(panels)
}

fn observe_panel(client: Option<&HcClient>, panel: &str) -> serde_json::Value {
    let Some(client) = client else {
        return json!("unknown");
    };
    match client.call_existing(
        "terminal.get",
        json!({"terminal": panel}),
        Duration::from_secs(3),
    ) {
        Ok(term) if term["state"] == "live" => {
            let report = terminal_report(&term);
            json!(report.state.unwrap_or(if report.reported {
                "unknown"
            } else {
                "unreported"
            }))
        }
        Ok(_) => json!("not running"),
        Err(e) if e.is_not_found() => json!("not running"),
        Err(HcError::Connect(_)) => json!("not running"),
        Err(_) => json!("unknown"),
    }
}
