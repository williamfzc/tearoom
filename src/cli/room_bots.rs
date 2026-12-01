//! Room roster and coordinator management: `tearoom room bots`.
use super::{open_store, parse, print_json};
use crate::collab::panel_name;
use crate::collab::terminal_report;
use crate::hc::{HcClient, HcError};
use crate::mentions::parse_explicit;
use anyhow::{anyhow, bail, Result};
use serde_json::json;
use std::time::Duration;

pub(super) fn room_bots_command(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &["room", "add", "remove", "coordinator"],
        &["observe"],
    )?;
    if args.help("Usage: tearoom room bots --room <room> [--add <bot,...>] [--remove <bot,...>] [--coordinator <bot>] [--observe]") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let store = open_store()?;
    let add = parse_explicit(args.get("add")).map_err(|e| anyhow!(e))?;
    let remove = parse_explicit(args.get("remove")).map_err(|e| anyhow!(e))?;
    let coord = args.values.get("coordinator").map(String::as_str);

    let room = if !add.is_empty() || !remove.is_empty() || coord.is_some() {
        store.update_room_bots(room_ref, &add, &remove, coord)?
    } else {
        store.resolve_room(room_ref)?
    };

    if !args.switches.contains("observe") {
        return print_json(&json!({
            "room": room.id,
            "roster": room.roster,
            "coordinator": room.coordinator,
        }));
    }

    let client = HcClient::from_env().ok();
    let mut entries = Vec::with_capacity(room.roster.len());
    for bot_id in &room.roster {
        let name = store
            .get_bot(bot_id)?
            .map(|b| b.name)
            .unwrap_or_else(|| bot_id.clone());
        let panel = panel_name(store.root(), &room.id, bot_id)?;
        let observed = observe_panel(client.as_ref(), &panel);
        entries.push(json!({
            "id": bot_id,
            "name": name,
            "panel": panel,
            "status": observed,
        }));
    }
    print_json(&json!({
        "room": room.id,
        "roster": entries,
        "coordinator": room.coordinator,
    }))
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
