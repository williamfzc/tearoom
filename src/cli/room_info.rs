//! Room editing, filtered listing, and inspection: `room update|list|show`.
use super::room_observe::{in_flight, observe_panels};
use super::{open_store, parse, print_json};
use crate::collab::dispatch::open_wake_entry;
use crate::collab::join_recipe;
use crate::collab::progress::{needs_you_reasons, project_owner_ask, project_progress};
use crate::collab::wake_records::project_open_wakes;
use crate::core::Room;
use crate::mentions::parse_explicit;
use crate::store::dispatch_db::DeliveryState;
use crate::store::rooms::{RoomFilter, RoomUpdate};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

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
    let before = store.resolve_room(room)?;
    // Removing a Bot the Room does not carry is a mistake, not a no-op.
    for token in &remove_bots {
        let bot = store.resolve_bot(token)?;
        if !before.roster.contains(&bot.id) {
            bail!("bot {token:?} is not on the Room roster");
        }
    }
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
    // A wake that regained a recipient is in-flight work again: the same
    // activation a wake write uses brings the service back to schedule it.
    if wake_regained_recipient(&store, &before, &updated)? {
        super::service::activate(store.root())?;
    }
    print_json(&updated)
}

/// Whether the roster change gave some open, unexpired wake its first
/// recipient back: dormancy had parked it, and it can fire again now.
fn wake_regained_recipient(store: &Store, before: &Room, after: &Room) -> Result<bool> {
    let now = chrono::Utc::now();
    Ok(project_open_wakes(&store.read(&after.id, 0, None)?)
        .into_iter()
        .filter(|wake| !wake.expired(now))
        .any(|wake| wake.is_dormant(&before.roster) && !wake.is_dormant(&after.roster)))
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
        || val["outcome"]
            .as_str()
            .is_some_and(|o| o.to_ascii_lowercase().contains(q))
}

fn room_summary_json(store: &Store, room: &Room, observe: bool) -> Result<serde_json::Value> {
    let records = store.read(&room.id, 0, None)?;
    let deliveries = store.list_deliveries(Some(&room.id))?;
    let unknown_delivery = deliveries.iter().any(|d| d.state == DeliveryState::Unknown);
    let mut val = room_summary_from(store, room, &records, unknown_delivery, observe)?;
    // Messages the Room is still waiting to have delivered, visible where
    // the conversation is read instead of only in the delivery ledger.
    val["undelivered"] = json!(deliveries.iter().filter(|d| in_flight(d.state)).count());
    val["joinRecipe"] = json!(join_recipe(store.root(), room.number, &room.id));
    let runs = store.list_wake_runs(Some(&room.id))?;
    val["openWakes"] = json!(project_open_wakes(&records)
        .iter()
        .filter(|wake| !wake.expired(chrono::Utc::now()))
        .map(|wake| open_wake_entry(&records, &runs, &room.roster, wake))
        .collect::<Vec<_>>());
    Ok(val)
}

pub(super) fn room_summary_from(
    store: &Store,
    room: &Room,
    records: &[crate::core::Record],
    unknown_delivery: bool,
    observe: bool,
) -> Result<serde_json::Value> {
    let progress = project_progress(room.parent.is_some(), records, &room.roster);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn summary_with_deliveries() -> (Store, Room) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Builder", &["pi".to_owned()]).unwrap();
        let room = store
            .create_room("Ops", None, std::slice::from_ref(&bot.id), None, &[])
            .unwrap();
        for _ in 0..3 {
            store
                .append(
                    &room.id,
                    crate::core::AppendRequest {
                        author: &bot.id,
                        content: "\"working\"",
                        idempotency_key: "",
                        allow_runtime_author: false,
                    },
                )
                .unwrap();
        }
        let row = |seq: u64, state: DeliveryState| crate::store::dispatch_db::DeliveryRow {
            room_id: room.id.clone(),
            seq,
            bot_id: bot.id.clone(),
            panel: format!("tr-{seq}"),
            state,
            error: String::new(),
            source_child_room: None,
            attempts: 0,
        };
        store
            .insert_delivery(&row(1, DeliveryState::Pending))
            .unwrap();
        store
            .insert_delivery(&row(2, DeliveryState::Submitted))
            .unwrap();
        store
            .insert_delivery(&row(3, DeliveryState::Completed))
            .unwrap();
        (store, room)
    }

    #[test]
    fn room_show_counts_undelivered_and_carries_the_join_recipe() {
        let (store, room) = summary_with_deliveries();
        let val = room_summary_json(&store, &room, false).unwrap();
        // Pending and submitted wait; the completed one does not.
        assert_eq!(val["undelivered"], 2);
        assert_eq!(val["needs_you"], json!([]));
        let recipe = val["joinRecipe"].as_str().unwrap();
        assert!(
            recipe.contains(&format!("tearoom send --room '#{}'", room.number)),
            "{recipe}"
        );
        assert!(recipe.ends_with("say what you want from the Bot in the send line above"));
    }
}
