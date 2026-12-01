//! Room lifecycle CLI: `room init|update|list|show|delete|bots`.
use super::{open_store, parse, print_json, room_bots, room_delete, room_info};
use crate::core::{escape_json, AppendRequest, OWNER_AUTHOR};
use crate::mentions::parse_explicit;
use anyhow::{anyhow, bail, Result};

pub(super) fn room_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom room <init|update|list|show|delete|bots> [flags]");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom room <init|update|list|show|delete|bots> [flags]");
        return Ok(());
    }
    match action.as_str() {
        "init" => init_room(rest),
        "update" => room_info::update_room_command(rest),
        "list" => room_info::list_rooms_command(rest),
        "show" => room_info::show_room_command(rest),
        "delete" => room_delete::delete_room_command(rest),
        "bots" => room_bots::room_bots_command(rest),
        _ => bail!("unknown room command {action:?}"),
    }
}

fn init_room(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &["title", "bot", "parent", "coordinator", "note"],
        &[],
    )?;
    if args.help("Usage: tearoom room init --title <title> --bot <bot,...> [--parent <room>] [--coordinator <bot>] [--note <text>]") {
        return Ok(());
    }
    args.no_positional()?;
    let title = args.get("title").trim();
    if title.is_empty() {
        bail!("--title is required");
    }
    let bots_raw = args.get("bot").trim();
    if bots_raw.is_empty() {
        bail!("--bot is required: a Room must start with at least one Bot");
    }
    let bot_refs = parse_explicit(bots_raw).map_err(|e| anyhow!(e))?;
    if bot_refs.is_empty() {
        bail!("--bot is required: a Room must start with at least one Bot");
    }
    let store = open_store()?;
    let room = store.create_room(
        title,
        args.values.get("parent").map(String::as_str),
        &bot_refs,
        args.values.get("coordinator").map(String::as_str),
    )?;
    if let Some(note) = args.values.get("note").map(String::as_str) {
        if !note.trim().is_empty() {
            let content = escape_json(serde_json::to_string(note)?);
            store.append(
                &room.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &content,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )?;
        }
    }
    print_json(&room)
}
