//! Global Bot management CLI: `bot create|update|delete|list|show|thread`.
use super::{open_store, parse, print_json, refuse_worker, require};
use crate::collab::bot_home::{ensure_bot_home, extract_purpose};
use crate::collab::runtime::Runtime;
use crate::core::Bot;
use crate::store::Store;
use anyhow::{bail, Result};
use serde_json::json;

pub(super) fn bot_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom bot <create|update|delete|list|show|thread> [flags]");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom bot <create|update|delete|list|show|thread> [flags]");
        return Ok(());
    }
    match action.as_str() {
        "create" => create_bot(rest),
        "update" => update_bot(rest),
        "delete" => delete_bot(rest),
        "list" => list_bots(rest),
        "show" => show_bot(rest),
        "thread" => thread_command(rest),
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
    let mut owned_projects = Vec::new();
    if let Ok(bot) = store.resolve_bot(bot_ref) {
        if let Some(did) = store.bot_direct_project(&bot.id)? {
            owned_projects.push(did);
        }
        for side in store.list_bot_side_projects(&bot.id)? {
            owned_projects.push(side.id);
        }
    }
    let deleted = store.delete_bot(bot_ref, args.switches.contains("confirm"))?;
    if !owned_projects.is_empty() {
        if let Ok(runtime) = super::hc_runtime(&store) {
            for pid in owned_projects {
                let _ = runtime.stop_project(&pid);
            }
        }
    }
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

fn thread_command(args: &[String]) -> Result<()> {
    let usage = "Usage: tearoom bot thread <create|list|close> [flags]";
    let Some((action, rest)) = args.split_first() else {
        println!("{usage}");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("{usage}");
        return Ok(());
    }
    match action.as_str() {
        "create" => thread_create(rest),
        "list" => thread_list(rest),
        "close" => thread_close(rest),
        _ => bail!("unknown bot thread command {action:?}"),
    }
}

fn thread_create(args: &[String]) -> Result<()> {
    let a = parse(args, &["bot", "title"], &[])?;
    if a.help("Usage: tearoom bot thread create --bot <bot> [--title <title>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("create Bot side sessions")?;
    require(a.get("bot"), "--bot")?;
    let store = open_store()?;
    let title = a.values.get("title").map(String::as_str);
    print_json(&store.create_bot_side_project(a.get("bot"), title)?)
}

fn thread_list(args: &[String]) -> Result<()> {
    let a = parse(args, &["bot"], &[])?;
    if a.help("Usage: tearoom bot thread list --bot <bot>") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("bot"), "--bot")?;
    let store = open_store()?;
    let bot = store.resolve_bot(a.get("bot"))?;
    if let Some(direct_id) = store.bot_direct_project(&bot.id)? {
        let created = store
            .get_project(&direct_id)?
            .map(|p| p.created)
            .unwrap_or_else(|| bot.created.clone());
        print_json(&json!({
            "id": direct_id,
            "bot": bot.id,
            "kind": "main",
            "title": "Main",
            "created": created,
        }))?;
    }
    for side in store.list_bot_side_projects(&bot.id)? {
        print_json(&json!({
            "id": side.id,
            "bot": bot.id,
            "kind": "side",
            "title": side.title,
            "created": side.created,
        }))?;
    }
    Ok(())
}

fn thread_close(args: &[String]) -> Result<()> {
    let a = parse(args, &["project"], &["confirm"])?;
    if a.help("Usage: tearoom bot thread close --project <project> --confirm") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("close Bot side sessions")?;
    require(a.get("project"), "--project")?;
    if !a.switches.contains("confirm") {
        bail!("repeat with --confirm to close this side session");
    }
    let store = open_store()?;
    let project = store.resolve_project(a.get("project"))?;
    let Some(bot_id) = project.side_bot_id.clone() else {
        bail!(
            "project {:?} is not a Bot side session; only side sessions can be closed here",
            project.id
        );
    };
    super::hc_runtime(&store)?.stop_project(&project.id)?;
    let deleted = store.delete_project(&project.id)?;
    print_json(&json!({
        "id": deleted.id,
        "bot": bot_id,
        "closed": true,
        "deleted": true,
    }))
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
