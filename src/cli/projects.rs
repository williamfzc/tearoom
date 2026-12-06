//! Format-6 Project commands: membership, read-side views, inbox, and immutable Records.
use super::views::{project_row, project_summary, Live};
use super::{open_store, parse, parse_seq, print_json, refuse_worker, require, split_refs};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn project_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom project <create|update|list|show|delete|restart|send|read|inbox>")
    };
    match action.as_str() {
        "create" => create(rest),
        "update" => update(rest),
        "list" => list(rest),
        "show" => show(rest),
        "delete" => delete(rest),
        "restart" => restart(rest),
        "send" => super::project_write::send(rest),
        "read" => read(rest),
        "inbox" => inbox(rest),
        _ => bail!("unknown project command {action:?}"),
    }
}

fn create(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["title", "bot"], &[])?;
    if a.help("Usage: tearoom project create --title <title> [--bot <bot,...>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("create Projects")?;
    let bots = split_refs(a.get("bot"));
    if a.get("title").trim().is_empty() {
        bail!("--title is required")
    }
    // Project creation is a first-launch write, so it must be independent of
    // Bot setup while retaining the shared Store's retired-workspace gate.
    let store = Store::open_or_init_default()?;
    print_json(&store.create_project(a.get("title"), &bots)?)
}

fn update(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "title", "add-bot", "remove-bot"], &[])?;
    if a.help("Usage: tearoom project update --project <project> [--title <title>] [--add-bot <bot,...>] [--remove-bot <bot,...>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("update Projects")?;
    require(a.get("project"), "--project")?;
    let add = split_refs(a.get("add-bot"));
    let remove = split_refs(a.get("remove-bot"));
    if !a.values.contains_key("title") && add.is_empty() && remove.is_empty() {
        bail!("provide --title, --add-bot, or --remove-bot")
    }
    print_json(&open_store()?.update_project(
        a.get("project"),
        a.values.get("title").map(String::as_str),
        &add,
        &remove,
    )?)
}

fn list(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["bot"], &[])?;
    if a.help("Usage: tearoom project list [--bot <bot>]") {
        return Ok(());
    }
    a.no_positional()?;
    let store = open_store()?;
    let bot = a
        .values
        .get("bot")
        .map(|r| store.resolve_bot(r))
        .transpose()?
        .map(|b| b.id);
    let workers = store.list_workers(None)?;
    for row in store.list_projects(bot.as_deref())? {
        print_json(&project_row(&store, &row, &workers)?)?;
    }
    Ok(())
}

fn show(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project"], &["observe"])?;
    if a.help("Usage: tearoom project show --project <project> [--observe]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("project"), "--project")?;
    let store = open_store()?;
    let p = store.resolve_project(a.get("project"))?;
    let workers = store.list_workers(None)?;
    let live = if a.switches.contains("observe") {
        Live::observe(&store)?
    } else {
        Live::off()
    };
    print_json(&project_summary(&store, &p, &workers, &live)?)
}

fn delete(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project"], &["confirm"])?;
    if a.help("Usage: tearoom project delete --project <project> [--confirm]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("delete Projects")?;
    require(a.get("project"), "--project")?;
    if !a.switches.contains("confirm") {
        bail!("repeat with --confirm to delete Project")
    }
    let p = open_store()?.delete_project(a.get("project"))?;
    print_json(&json!({"id": p.id, "deleted": true}))
}

fn restart(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "bot"], &["confirm"])?;
    if a.help("Usage: tearoom project restart --project <project> --bot <bot> [--confirm]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("restart Bot sessions")?;
    require(a.get("project"), "--project")?;
    require(a.get("bot"), "--bot")?;
    let store = open_store()?;
    let p = store.resolve_project(a.get("project"))?;
    let bot = store.resolve_bot(a.get("bot"))?;
    if !p.bots.contains(&bot.id) {
        bail!("Bot {:?} is not on Project roster", bot.name)
    }
    super::service::restart(store.root(), &p.id, &bot.id, a.switches.contains("confirm"))
}

fn read(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "after", "tail"], &[])?;
    if a.help("Usage: tearoom project read --project <project> [--after e<seq>] [--tail <n>]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("project"), "--project")?;
    let after = parse_seq(a.get("after"))?;
    let tail = super::parse_tail(a.get("tail"))?;
    for row in open_store()?.read_project(a.get("project"), after, tail)? {
        print_json(&row)?;
    }
    Ok(())
}

fn inbox(raw: &[String]) -> Result<()> {
    if let Some((action, rest)) = raw.split_first() {
        if action == "ack" {
            return inbox_ack(rest);
        }
    }
    inbox_list(raw)
}

fn inbox_bot(store: &crate::store::Store, flag: Option<&str>) -> Result<String> {
    let raw = match flag.map(str::trim) {
        Some("") => bail!("--bot cannot be empty"),
        Some(v) => v.to_owned(),
        None => std::env::var("TEAROOM_ACTOR")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| anyhow!("--bot or TEAROOM_ACTOR is required"))?,
    };
    Ok(store.resolve_bot(&raw)?.id)
}

fn inbox_list(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "bot"], &["all"])?;
    if a.help("Usage: tearoom project inbox --project <project> [--bot <bot>] [--all]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("project"), "--project")?;
    let store = open_store()?;
    let p = store.resolve_project(a.get("project"))?;
    let bot = inbox_bot(&store, a.values.get("bot").map(String::as_str))?;
    for row in store.inbox(&p.id, &bot, a.switches.contains("all"))? {
        print_json(&row)?;
    }
    Ok(())
}

fn inbox_ack(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "bot", "up-to"], &[])?;
    if a.help(
        "Usage: tearoom project inbox ack --project <project> [--bot <bot>] --up-to <inbox-seq>",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("acknowledge a Bot inbox")?;
    require(a.get("project"), "--project")?;
    let store = open_store()?;
    let bot = inbox_bot(&store, a.values.get("bot").map(String::as_str))?;
    let n: u64 = a
        .get("up-to")
        .parse()
        .map_err(|_| anyhow!("--up-to must be a positive inbox sequence"))?;
    if n == 0 {
        bail!("--up-to must be a positive inbox sequence");
    }
    print_json(&json!({"acknowledged": store.ack_inbox(a.get("project"), &bot, n)?}))
}
