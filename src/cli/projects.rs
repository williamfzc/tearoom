//! Format-6 Project commands: membership, read-side views, inbox, and immutable Records.
use super::views::{project_row, project_summary, Live};
use super::{open_store, parse, parse_seq, print_json, refuse_worker, require, split_refs};
use crate::collab::inbox::InboxPump;
use crate::collab::runtime::Runtime;
use crate::store::staged_queue::QueueScope;
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn project_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom project <create|update|list|show|delete|restart|new-session|send|read|inbox|queue>")
    };
    match action.as_str() {
        "create" => create(rest),
        "update" => update(rest),
        "list" => list(rest),
        "show" => show(rest),
        "delete" => delete(rest),
        "restart" => restart_mode(rest, false),
        "new-session" => restart_mode(rest, true),
        "send" => super::project_write::send(rest),
        "read" => read(rest),
        "inbox" => inbox(rest),
        "queue" => super::queue::project_queue(rest),
        _ => bail!("unknown project command {action:?}"),
    }
}

fn create(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["title", "description", "bot"], &[])?;
    if a.help(
        "Usage: tearoom project create --title <title> [--description <text>] [--bot <bot,...>]",
    ) {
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
    print_json(&store.create_project_with_description(
        a.get("title"),
        a.get("description"),
        &bots,
    )?)
}

fn update(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &["project", "title", "description", "add-bot", "remove-bot"],
        &[],
    )?;
    if a.help("Usage: tearoom project update --project <project> [--title <title>] [--description <text>] [--add-bot <bot,...>] [--remove-bot <bot,...>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("update Projects")?;
    require(a.get("project"), "--project")?;
    let add = split_refs(a.get("add-bot"));
    let remove = split_refs(a.get("remove-bot"));
    if !a.values.contains_key("title")
        && !a.values.contains_key("description")
        && add.is_empty()
        && remove.is_empty()
    {
        bail!("provide --title, --description, --add-bot, or --remove-bot")
    }
    print_json(&open_store()?.update_project_with_description(
        a.get("project"),
        a.values.get("title").map(String::as_str),
        a.values.get("description").map(String::as_str),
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
        bail!("repeat with --confirm to delete Project and its entire folder")
    }
    let store = open_store()?;
    let target = store.resolve_project(a.get("project"))?;
    if target.direct_bot_id.is_some() {
        bail!("cannot delete a Bot's direct chat directly; delete the Bot instead");
    }
    super::hc_runtime(&store)?.stop_project(&target.id)?;
    let p = store.delete_project(&target.id)?;
    print_json(&json!({"id": p.id, "deleted": true}))
}

fn restart_mode(raw: &[String], dedicated: bool) -> Result<()> {
    let switches: &[&str] = if dedicated {
        &["confirm"]
    } else {
        &["confirm", "new-session", "stop"]
    };
    let a = parse(raw, &["project", "bot"], switches)?;
    let usage = if dedicated {
        "Usage: tearoom project new-session --project <project> --bot <bot> --confirm"
    } else {
        "Usage: tearoom project restart --project <project> --bot <bot> [--confirm] [--new-session | --stop]"
    };
    if a.help(usage) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("restart Bot sessions")?;
    require(a.get("project"), "--project")?;
    require(a.get("bot"), "--bot")?;
    let new_session = dedicated || a.switches.contains("new-session");
    let stop = !dedicated && a.switches.contains("stop");
    if new_session && stop {
        bail!("--new-session and --stop cannot be combined");
    }
    let confirm = a.switches.contains("confirm");
    if new_session && !confirm {
        bail!("repeat with --confirm to start a new session and acknowledge its old inbox");
    }
    let store = open_store()?;
    let p = store.resolve_project(a.get("project"))?;
    let bot = store.resolve_bot(a.get("bot"))?;
    if !p.bots.contains(&bot.id) {
        bail!("Bot {:?} is not on Project roster", bot.name)
    }
    let reset = if new_session {
        Some(store.start_new_session(&p.id, &bot.id)?)
    } else {
        None
    };
    // Pause staged messages and drain unread inbox items before stopping so
    // the service pump does not immediately re-launch and re-knock the Bot.
    let stopped_acked = if stop {
        let _ = store.pause_staged_scope(QueueScope::Project, &p.id, Some(&bot.id))?;
        if p.direct_bot_id.as_deref() == Some(bot.id.as_str()) {
            let _ = store.pause_staged_for_bot(QueueScope::Task, &bot.id)?;
        }
        match store.inbox(&p.id, &bot.id, false)?.last() {
            Some(last) => store.ack_inbox(&p.id, &bot.id, last.inbox_seq)?,
            None => 0,
        }
    } else {
        0
    };
    let root = store.root().to_path_buf();
    let panel = match super::service::restart_if_running(&root, &p.id, &bot.id, confirm)? {
        Some(result) => result["panel"].as_str().unwrap_or("panel").to_owned(),
        None => {
            // A stopped service must not make the durable boundary depend on
            // starting one. Stop an existing panel directly when hc is reachable.
            let runtime = super::hc_runtime(&store)?;
            InboxPump::default().restart(&store, &runtime, &p.id, &bot.id, confirm)?
        }
    };
    if let Some((record, acknowledged)) = reset {
        print_json(
            &json!({"project": p.id, "bot": bot.id, "new_session": true, "seq": record.seq, "acknowledged": acknowledged, "panel": panel}),
        )
    } else if stop {
        print_json(
            &json!({"project": p.id, "bot": bot.id, "stopped": true, "acknowledged": stopped_acked, "panel": panel}),
        )
    } else {
        println!("restarted {panel}\nthe next message starts a fresh conversation");
        Ok(())
    }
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
    match raw.split_first() {
        Some((a, rest)) if a == "ack" => inbox_ack(rest),
        _ => inbox_list(raw),
    }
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
