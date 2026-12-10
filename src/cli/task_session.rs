//! Task side-thread CLI commands: `task inbox`, `task inbox ack`,
//! `task restart`, and `task new-session`.
use super::{open_store, parse, print_json, refuse_worker, require};
use crate::collab::inbox::InboxPump;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn inbox(raw: &[String]) -> Result<()> {
    if let Some((action, rest)) = raw.split_first() {
        if action == "ack" {
            return inbox_ack(rest);
        }
    }
    inbox_list(raw)
}

pub(super) fn restart(raw: &[String]) -> Result<()> {
    restart_mode(raw, false)
}

pub(super) fn new_session(raw: &[String]) -> Result<()> {
    restart_mode(raw, true)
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
    let a = parse(raw, &["task", "bot"], &["all"])?;
    if a.help("Usage: tearoom task inbox --task <task> [--bot <bot>] [--all]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("task"), "--task")?;
    let store = open_store()?;
    let task = store.resolve_task(a.get("task"))?;
    let bot = inbox_bot(&store, a.values.get("bot").map(String::as_str))?;
    for row in store.task_inbox(&task.id, &bot, a.switches.contains("all"))? {
        print_json(&row)?;
    }
    Ok(())
}

fn inbox_ack(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task", "bot", "up-to"], &[])?;
    if a.help("Usage: tearoom task inbox ack --task <task> [--bot <bot>] --up-to <inbox-seq>") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("acknowledge a Bot inbox")?;
    require(a.get("task"), "--task")?;
    let store = open_store()?;
    let bot = inbox_bot(&store, a.values.get("bot").map(String::as_str))?;
    let n: u64 = a
        .get("up-to")
        .parse()
        .map_err(|_| anyhow!("--up-to must be a positive inbox sequence"))?;
    if n == 0 {
        bail!("--up-to must be a positive inbox sequence");
    }
    print_json(&json!({"acknowledged": store.ack_task_inbox(a.get("task"), &bot, n)?}))
}

fn restart_mode(raw: &[String], dedicated: bool) -> Result<()> {
    let switches: &[&str] = if dedicated {
        &["confirm"]
    } else {
        &["confirm", "new-session"]
    };
    let a = parse(raw, &["task", "bot"], switches)?;
    let usage = if dedicated {
        "Usage: tearoom task new-session --task <task> --bot <bot> --confirm"
    } else {
        "Usage: tearoom task restart --task <task> --bot <bot> [--confirm] [--new-session]"
    };
    if a.help(usage) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("restart Bot sessions")?;
    require(a.get("task"), "--task")?;
    require(a.get("bot"), "--bot")?;
    let new_session = dedicated || a.switches.contains("new-session");
    let confirm = a.switches.contains("confirm");
    if new_session && !confirm {
        bail!("repeat with --confirm to start a new session and acknowledge its old inbox");
    }
    let store = open_store()?;
    let task = store.resolve_task(a.get("task"))?;
    let bot = store.resolve_bot(a.get("bot"))?;
    let reset = if new_session {
        Some(store.start_new_task_session(&task.id, &bot.id)?)
    } else {
        None
    };
    let root = store.root().to_path_buf();
    let panel = match super::service::restart_task_if_running(&root, &task.id, &bot.id, confirm)? {
        Some(result) => result["panel"].as_str().unwrap_or("panel").to_owned(),
        None => {
            let runtime = super::hc_runtime(&store)?;
            InboxPump::default().restart_task(&store, &runtime, &task.id, &bot.id, confirm)?
        }
    };
    if let Some((record, acknowledged)) = reset {
        print_json(&json!({
            "task": task.id,
            "bot": bot.id,
            "new_session": true,
            "seq": record.seq,
            "acknowledged": acknowledged,
            "panel": panel,
        }))
    } else {
        print_json(&json!({
            "task": task.id,
            "bot": bot.id,
            "panel": panel,
            "restarted": true,
        }))
    }
}
