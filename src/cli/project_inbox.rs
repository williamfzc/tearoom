//! Project Bot inbox CLI subcommands (`project inbox` and `project inbox ack`).
use super::{open_store, parse, print_json, refuse_worker, require};
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn inbox(raw: &[String]) -> Result<()> {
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
