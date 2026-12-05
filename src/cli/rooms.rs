//! Room lifecycle CLI: `room create|update|list|show|restart|delete`.
use super::{open_store, parse, print_json, room_delete, room_info};
use crate::core::{derive_starter_title, escape_json, AppendRequest, OWNER_AUTHOR};
use crate::mentions::parse_explicit;
use anyhow::{anyhow, bail, Result};

pub(super) fn room_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom room <create|update|list|show|restart|delete> [flags]");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom room <create|update|list|show|restart|delete> [flags]");
        return Ok(());
    }
    match action.as_str() {
        "create" => create_room(rest),
        "update" => room_info::update_room_command(rest),
        "list" => room_info::list_rooms_command(rest),
        "show" => room_info::show_room_command(rest),
        "restart" => restart_room(rest),
        "delete" => room_delete::delete_room_command(rest),
        _ => bail!("unknown room command {action:?}"),
    }
}

fn create_room(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &["title", "bot", "parent", "coordinator", "tag", "note"],
        &["direct"],
    )?;
    if args.help("Usage: tearoom room create [--title <title>] --bot <bot,...> [--parent <room>] [--coordinator <bot>] [--tag <tag>...] [--note <text>]\n       tearoom room create --direct --bot <bot>") {
        return Ok(());
    }
    args.no_positional()?;
    let bots_raw = args.get("bot").trim();
    if bots_raw.is_empty() {
        bail!("--bot is required: a Room must start with at least one Bot");
    }
    let bot_refs = parse_explicit(bots_raw).map_err(|e| anyhow!(e))?;
    if bot_refs.is_empty() {
        bail!("--bot is required: a Room must start with at least one Bot");
    }
    let tags = args.repeated.get("tag").cloned().unwrap_or_default();
    let store = open_store()?;
    if args.switches.contains("direct") {
        if bot_refs.len() != 1 {
            bail!("--direct takes exactly one --bot");
        }
        if ["title", "parent", "coordinator", "note"]
            .iter()
            .any(|flag| args.values.contains_key(*flag))
            || !tags.is_empty()
        {
            bail!("--direct takes only --bot: a direct Room is named after its Bot and has no parent, coordinator, tags, or note");
        }
        let (room, _) = store.ensure_direct_room(&bot_refs[0])?;
        return print_json(&room);
    }
    let note_opt = args.values.get("note").map(String::as_str);
    let title = match args.get("title").trim() {
        "" => note_opt
            .and_then(derive_starter_title)
            .ok_or_else(|| anyhow!("--title is required when --note is omitted or blank"))?,
        explicit => explicit.to_owned(),
    };
    let room = store.create_room(
        &title,
        args.values.get("parent").map(String::as_str),
        &bot_refs,
        args.values.get("coordinator").map(String::as_str),
        &tags,
    )?;
    if let Some(note) = note_opt {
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
    // The wake envelope advertises the parent's files directory as
    // TEAROOM_PARENT_FILES; create it so an Agent's first `ls` cannot fail.
    if let Some(parent) = &room.parent {
        store.ensure_room_files_dir(parent)?;
    }
    // The same projection `room list` gives: a fresh task Room reads as todo.
    let records = store.read(&room.id, 0, None)?;
    print_json(&room_info::room_summary_from(
        &store, &room, &records, false, false,
    )?)
}

fn restart_room(args: &[String]) -> Result<()> {
    let args = parse(args, &["room", "bot"], &["confirm"])?;
    if args.help("Usage: tearoom room restart --room <room> --bot <bot> [--confirm]") {
        return Ok(());
    }
    args.no_positional()?;
    let (room_ref, bot_ref) = (args.get("room").trim(), args.get("bot").trim());
    if room_ref.is_empty() || bot_ref.is_empty() {
        bail!("--room and --bot are required");
    }
    let store = open_store()?;
    let room = store.resolve_room(room_ref)?;
    let bot = store.resolve_bot(bot_ref)?;
    super::service::restart(
        store.root(),
        &room.id,
        &bot.id,
        args.switches.contains("confirm"),
    )
}
