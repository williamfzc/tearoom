//! The Task comment write path. `task note` builds a structured comment
//! Record, resolves `@`-mentions and owner ask options, and wakes assigned or
//! mentioned Bots through their Direct Project mailboxes.
use super::{
    author, env, open_store, parse, parse_ack_up_to, parse_seq, print_record_with_ack, require,
    split_refs, worker_identity,
};
use crate::collab::follow_up;
use crate::collab::validate_ask_object;
use crate::core::{AppendRequest, WorkerState, OWNER_AUTHOR};
use crate::store::attachments;
use crate::store::Store;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};

pub(super) fn note(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &[
            "task",
            "text",
            "as",
            "to",
            "reply-to",
            "ask-option",
            "ask-json",
            "ask-action",
            "idempotency-key",
            "attachment",
            "project",
            "ack-up-to",
        ],
        &["quiet", "follow-up"],
    )?;
    if a.help(
        "Usage: tearoom task note --task <task> --text <text> [--as <author>] [--to @<bot|owner>,...] [--quiet] [--follow-up] [--reply-to <seq>] [--ask-option <label>... | --ask-json <json>] [--ask-action skip] [--attachment <json>] [--idempotency-key <key>] [--ack-up-to <inbox-seq> [--project <project>]]",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("task"), "--task")?;
    if a.get("text").trim().is_empty() && !a.repeated.contains_key("attachment") {
        require(a.get("text"), "--text")?;
    }
    let store = open_store()?;
    let task = store.resolve_task(a.get("task"))?;
    let is_worker;
    let actor = if let Some((wid, bound_task)) = worker_identity() {
        if a.values.contains_key("as") {
            bail!("a Worker may not pass --as");
        }
        for flag in [
            "to",
            "quiet",
            "ask-option",
            "ask-json",
            "ask-action",
            "follow-up",
            "project",
            "ack-up-to",
        ] {
            if a.values.contains_key(flag)
                || a.switches.contains(flag)
                || a.repeated.contains_key(flag)
            {
                bail!("a Worker may not pass --{flag}");
            }
        }
        if bound_task != task.id {
            bail!("Worker {wid} may only write to its bound Task {bound_task}");
        }
        let worker = store
            .get_worker(&wid)?
            .ok_or_else(|| anyhow!("unknown Worker {wid:?}"))?;
        if worker.state != WorkerState::Running {
            bail!(
                "Worker {wid} is {} and may no longer write",
                worker.state.as_str()
            );
        }
        is_worker = true;
        wid
    } else {
        is_worker = false;
        author(&store, a.values.get("as").map(String::as_str))?
    };
    if a.values.contains_key("project") && !a.values.contains_key("ack-up-to") {
        bail!("--project on task note is only valid with --ack-up-to");
    }
    let ack_target = match parse_ack_up_to(&actor, a.values.get("ack-up-to").map(String::as_str))? {
        None => None,
        Some(seq) => {
            let proj = match a
                .values
                .get("project")
                .map(String::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .or_else(|| env("TEAROOM_PROJECT"))
            {
                Some(project_ref) => store.resolve_project(&project_ref)?.id,
                None => store
                    .bot_direct_project(&actor)?
                    .ok_or_else(|| anyhow!("--ack-up-to requires --project or TEAROOM_PROJECT"))?,
            };
            Some((proj, seq))
        }
    };

    let mut obj = Map::new();
    obj.insert("text".into(), json!(a.get("text")));
    let refs = attachments::parse_references(
        a.repeated
            .get("attachment")
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    )?;
    if !refs.is_empty() {
        obj.insert("attachments".into(), serde_json::to_value(refs)?);
    }
    if !a.get("reply-to").is_empty() {
        let seq = parse_seq(a.get("reply-to"))?;
        if seq == 0 {
            bail!("--reply-to must name a positive sequence");
        }
        obj.insert("reply_to".into(), json!(seq));
    }

    let has_ask_options = a
        .repeated
        .get("ask-option")
        .is_some_and(|opts| !opts.is_empty());
    let has_ask_json = a.values.contains_key("ask-json");
    if has_ask_options && has_ask_json {
        bail!("--ask-option and --ask-json cannot be combined");
    }
    let mentions = resolve_mentions(
        &store,
        split_refs(a.get("to")),
        has_ask_options || has_ask_json,
    )?;
    if let Some(options) = a.repeated.get("ask-option").filter(|o| !o.is_empty()) {
        for opt in options {
            if opt.trim().is_empty() {
                bail!("--ask-option cannot be empty");
            }
        }
        obj.insert("ask".into(), json!({"options": options}));
    } else if has_ask_json {
        let ask: Value = serde_json::from_str(a.get("ask-json"))
            .map_err(|e| anyhow!("invalid --ask-json: {e}"))?;
        validate_ask_object(&ask).map_err(|e| anyhow!("invalid --ask-json: {e}"))?;
        obj.insert("ask".into(), ask);
    }
    if !mentions.is_empty() {
        obj.insert("mentions".into(), json!(mentions));
    }
    if a.switches.contains("quiet") {
        obj.insert("quiet".into(), json!(true));
    }
    if let Some(action) = a.values.get("ask-action").map(|s| s.trim()) {
        if action != "skip" {
            bail!("--ask-action must be \"skip\", got {action:?}");
        }
        if !obj.contains_key("reply_to") {
            bail!("--ask-action skip requires --reply-to <seq>");
        }
        obj.insert("ask_action".into(), json!("skip"));
    }

    let has_bot_mentions = mentions.iter().any(|recipient| recipient != OWNER_AUTHOR);
    let only_owner_targeted = !mentions.is_empty() && !has_bot_mentions;
    let notify = if is_worker
        || task.status.is_closed()
        || a.switches.contains("quiet")
        || only_owner_targeted
    {
        Vec::new()
    } else {
        let mut targets = task.assignees.clone();
        for recipient in &mentions {
            if recipient != OWNER_AUTHOR && !targets.contains(recipient) {
                targets.push(recipient.clone());
            }
        }
        targets.retain(|id| id != &actor);
        targets
    };

    let content = serde_json::Value::Object(obj).to_string();
    let req = AppendRequest {
        author: &actor,
        content: &content,
        idempotency_key: a.get("idempotency-key"),
        allow_runtime_author: false,
    };
    let record = store.append_task_comment(&task.id, req, &notify)?;
    if !notify.is_empty() {
        super::service::activate(store.root()).with_context(|| {
            format!(
                "Record e{} is saved but the local service did not start",
                record.seq
            )
        })?;
    }
    // A follow-up is delivery intent, not stored state: the Record above is
    // already durable, so a terminal that cannot be reached changes nothing.
    if a.switches.contains("follow-up") && !notify.is_empty() {
        let delivered = super::hc_runtime(&store)
            .and_then(|runtime| follow_up::deliver_task(&store, &runtime, &task, &notify));
        if let Err(error) = delivered {
            eprintln!("follow-up not delivered: {error:#}");
        }
    }
    print_record_with_ack(
        &store,
        &actor,
        &record,
        ack_target.as_ref().map(|(p, s)| (p.as_str(), *s)),
    )
}

fn resolve_mentions(store: &Store, refs: Vec<String>, has_ask: bool) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for reference in refs {
        let reference = reference.trim().trim_start_matches('@');
        let target = if reference.eq_ignore_ascii_case(OWNER_AUTHOR) {
            OWNER_AUTHOR.to_owned()
        } else {
            store.resolve_bot(reference)?.id
        };
        if !out.contains(&target) {
            out.push(target);
        }
    }
    if has_ask && !out.iter().any(|m| m == OWNER_AUTHOR) {
        out.push(OWNER_AUTHOR.to_owned());
    }
    Ok(out)
}
