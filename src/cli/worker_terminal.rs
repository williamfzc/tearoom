//! CLI commands for inspecting and sending interactive input to live Worker
//! terminals (`worker read` and `worker input`).
use super::super::{author, hc_runtime, open_store, parse, print_json, refuse_worker, require};
use crate::collab::worker_runtime::WorkerInput;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

pub(super) fn read(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["worker", "lines"], &[])?;
    if a.help("Usage: tearoom worker read --worker <worker> [--lines <n>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("read Worker terminals")?;
    require(a.get("worker"), "--worker")?;
    let lines: u32 = if a.get("lines").is_empty() {
        40
    } else {
        a.get("lines")
            .parse()
            .map_err(|_| anyhow!("--lines must be a non-negative integer"))?
    };
    let store = open_store()?;
    let row = store
        .get_worker(a.get("worker"))?
        .ok_or_else(|| anyhow!("unknown Worker {:?}", a.get("worker")))?;
    let reference = row.hc_address.as_deref().unwrap_or(&row.panel);
    let snap = hc_runtime(&store)?.read_worker_terminal(reference, &row.id, &row.task_id, lines)?;
    print_json(&json!({
        "worker": row.id,
        "task": row.task_id,
        "workerState": row.state.as_str(),
        "panel": row.panel,
        "address": snap.address,
        "live": snap.live,
        "terminalState": snap.state,
        "activity": snap.activity,
        "turn": snap.turn,
        "text": snap.text,
    }))
}

pub(super) fn input(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &["worker", "text", "key", "reason", "as"],
        &["interrupt"],
    )?;
    if a.help("Usage: tearoom worker input --worker <worker> (--text <text> | --key <key>... | --interrupt) [--reason <text>] [--as <author>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("send input to Worker terminals")?;
    require(a.get("worker"), "--worker")?;
    let keys: Vec<String> = a
        .repeated
        .get("key")
        .into_iter()
        .flatten()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .collect();
    let has_text = !a.get("text").is_empty();
    let has_keys = !keys.is_empty();
    let has_interrupt = a.switches.contains("interrupt");
    if usize::from(has_text) + usize::from(has_keys) + usize::from(has_interrupt) != 1 {
        bail!("provide exactly one of --text, --key, or --interrupt");
    }
    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    let row = store
        .get_worker(a.get("worker"))?
        .ok_or_else(|| anyhow!("unknown Worker {:?}", a.get("worker")))?;
    if !row.state.active() || row.stop_requested {
        bail!(
            "Worker {} is {} and cannot accept input",
            row.id,
            row.state.as_str()
        );
    }
    let (input, action, detail) = if has_text {
        let text = a.get("text").to_owned();
        (WorkerInput::Text(text.clone()), "text", json!(text))
    } else if has_keys {
        (WorkerInput::Keys(keys.clone()), "keys", json!(keys))
    } else {
        (WorkerInput::Interrupt, "interrupt", Value::Null)
    };
    let reference = row.hc_address.as_deref().unwrap_or(&row.panel);
    let receipt =
        hc_runtime(&store)?.send_worker_input(reference, &row.id, &row.task_id, &input)?;
    let seq = store.record_worker_input(
        &row.id,
        &actor,
        action,
        detail,
        &receipt.before_state,
        a.get("reason"),
    )?;
    print_json(&json!({
        "worker": row.id,
        "task": row.task_id,
        "address": receipt.address,
        "action": action,
        "beforeState": receipt.before_state,
        "seq": seq,
        "result": receipt.result,
    }))
}
