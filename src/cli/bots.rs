//! Global Bot management CLI: `bot create|update|delete|list|show`.
use super::{open_store, parse, print_json};
use crate::collab::bot_home::{ensure_bot_home, extract_purpose};
use crate::core::Bot;
use crate::store::Store;
use anyhow::{bail, Result};
use serde_json::json;

pub(super) fn bot_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom bot <create|update|delete|list|show> [flags]");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom bot <create|update|delete|list|show> [flags]");
        return Ok(());
    }
    match action.as_str() {
        "create" => create_bot(rest),
        "update" => update_bot(rest),
        "delete" => delete_bot(rest),
        "list" => list_bots(rest),
        "show" => show_bot(rest),
        _ => bail!("unknown bot command {action:?}"),
    }
}

fn create_bot(args: &[String]) -> Result<()> {
    let args = parse(args, &["name", "command", "arg", "soul"], &[])?;
    if args.help("Usage: tearoom bot create --name <name> --command <program> [--arg <arg>...] [--soul <text>]") {
        return Ok(());
    }
    args.no_positional()?;
    let name = args.get("name").trim();
    let program = args.get("command").trim();
    if name.is_empty() || program.is_empty() {
        bail!("--name and --command are required");
    }
    let mut command = vec![program.to_owned()];
    if let Some(extra) = args.repeated.get("arg") {
        command.extend(extra.iter().cloned());
    }
    let store = Store::open_or_init_default()?;
    let bot = store.create_bot(name, &command)?;
    let soul = args.values.get("soul").map(String::as_str);
    let home = ensure_bot_home(store.root(), &bot, soul)?;
    let direct = store.bot_direct_project(&bot.id)?;
    print_json(&bot_json(&bot, &home, direct.as_deref()))
}

fn update_bot(args: &[String]) -> Result<()> {
    let args = parse(args, &["bot", "name", "command", "arg", "soul"], &[])?;
    if args.help("Usage: tearoom bot update --bot <bot> [--name <new-name>] [--command <program> [--arg <arg>...]] [--soul <text>]") {
        return Ok(());
    }
    args.no_positional()?;
    let bot_ref = args.get("bot").trim();
    if bot_ref.is_empty() {
        bail!("--bot is required");
    }
    let new_name = args.values.get("name").map(String::as_str);
    let new_command = if let Some(prog) = args.values.get("command") {
        if prog.trim().is_empty() {
            bail!("--command cannot be empty");
        }
        let mut cmd = vec![prog.trim().to_owned()];
        if let Some(extra) = args.repeated.get("arg") {
            cmd.extend(extra.iter().cloned());
        }
        Some(cmd)
    } else if args.repeated.contains_key("arg") {
        bail!("--arg requires --command");
    } else {
        None
    };
    let soul = args.values.get("soul").map(String::as_str);
    if new_name.is_none() && new_command.is_none() && soul.is_none() {
        bail!("provide --name, --command, or --soul to update");
    }
    let store = open_store()?;
    let command_changed = new_command.is_some();
    let bot = store.update_bot(bot_ref, new_name, new_command.as_deref())?;
    let home = ensure_bot_home(store.root(), &bot, soul)?;
    if command_changed {
        eprintln!(
            "updated command for Bot {:?} ({}); running panels keep their current process",
            bot.name, bot.id
        );
    }
    let direct = store.bot_direct_project(&bot.id)?;
    print_json(&bot_json(&bot, &home, direct.as_deref()))
}

fn delete_bot(args: &[String]) -> Result<()> {
    let args = parse(args, &["bot"], &["confirm"])?;
    if args.help("Usage: tearoom bot delete --bot <bot> [--confirm]\n\nRemove the Bot from its Projects before deleting it.") {
        return Ok(());
    }
    args.no_positional()?;
    let bot_ref = args.get("bot").trim();
    if bot_ref.is_empty() {
        bail!("--bot is required");
    }
    let store = open_store()?;
    let deleted = store.delete_bot(bot_ref, args.switches.contains("confirm"))?;
    print_json(&json!({"id": deleted.id, "name": deleted.name, "deleted": true}))
}

fn list_bots(args: &[String]) -> Result<()> {
    let args = parse(args, &[], &[])?;
    if args.help("Usage: tearoom bot list") {
        return Ok(());
    }
    args.no_positional()?;
    let store = open_store()?;
    for bot in store.list_bots()? {
        let home = store.bot_home_dir(&bot.id);
        let direct = store.bot_direct_project(&bot.id)?;
        print_json(&bot_json(&bot, &home, direct.as_deref()))?;
    }
    Ok(())
}

fn show_bot(args: &[String]) -> Result<()> {
    let args = parse(args, &["bot"], &[])?;
    if args.help("Usage: tearoom bot show --bot <bot>") {
        return Ok(());
    }
    args.no_positional()?;
    let bot_ref = args.get("bot").trim();
    if bot_ref.is_empty() {
        bail!("--bot is required");
    }
    let store = open_store()?;
    let bot = store.resolve_bot(bot_ref)?;
    let home = store.bot_home_dir(&bot.id);
    let direct = store.bot_direct_project(&bot.id)?;
    print_json(&bot_json(&bot, &home, direct.as_deref()))
}

fn bot_json(bot: &Bot, home: &std::path::Path, direct: Option<&str>) -> serde_json::Value {
    json!({
        "id": bot.id,
        "name": bot.name,
        "command": bot.command,
        "home": home.display().to_string(),
        "purpose": extract_purpose(home),
        "directProjectId": direct,
        "created": bot.created,
    })
}
