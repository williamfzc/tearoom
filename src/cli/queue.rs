//! Staged queue CLI subcommands shared by `tearoom project queue` and
//! `tearoom task queue`.
use super::{author, open_store, parse, print_json, refuse_worker, require};
use crate::collab::follow_up;
use crate::store::staged_queue::{EnqueueStagedRequest, QueueScope, StagedMessage};
use crate::store::Store;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

mod content;
use content::{apply_reply_and_attachments, build_content, resolve_targets};

pub(super) fn project_queue(args: &[String]) -> Result<()> {
    dispatch(QueueScope::Project, args)
}

pub(super) fn task_queue(args: &[String]) -> Result<()> {
    dispatch(QueueScope::Task, args)
}

fn dispatch(scope: QueueScope, args: &[String]) -> Result<()> {
    let noun = scope.as_str();
    let usage = format!("Usage: tearoom {noun} queue <list|add|edit|remove|send-now|resume>");
    let Some((action, rest)) = args.split_first() else {
        bail!("{usage}");
    };
    match action.as_str() {
        "-h" | "--help" | "help" => {
            println!("{usage}");
            Ok(())
        }
        "list" => list(scope, rest),
        "add" => add(scope, rest),
        "edit" => edit(scope, rest),
        "remove" => remove(scope, rest),
        "send-now" => send_now(scope, rest),
        "resume" => resume(scope, rest),
        _ => bail!("unknown {noun} queue command {action:?}"),
    }
}

fn list(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(raw, &[flag], &[])?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue list --{flag} <{flag}>"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get(flag), &format!("--{flag}"))?;
    for item in open_store()?.list_staged_messages(scope, a.get(flag))? {
        print_json(&item)?;
    }
    Ok(())
}

fn add(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(
        raw,
        &[flag, "text", "to", "reply-to", "attachment", "as"],
        &[],
    )?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue add --{flag} <{flag}> --text <text> [--to @<bot>,...] [--reply-to <seq>] [--attachment <json>...] [--as <author>]"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("stage queued messages")?;
    require(a.get(flag), &format!("--{flag}"))?;
    if a.get("text").trim().is_empty() && !a.repeated.contains_key("attachment") {
        require(a.get("text"), "--text")?;
    }
    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    let (scope_id, target_bots, mentions) =
        resolve_targets(&store, scope, a.get(flag), &actor, a.get("to"))?;
    let content = build_content(&a, &mentions)?;
    let staged = store.enqueue_staged(EnqueueStagedRequest {
        scope_type: scope,
        scope_id: &scope_id,
        author: &actor,
        target_bots: &target_bots,
        content: &content,
    })?;
    if !staged.target_bots.is_empty() {
        let _ = super::service::activate(store.root());
    }
    print_json(&staged)
}

fn edit(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(
        raw,
        &["id", "text", "to", "reply-to", "attachment"],
        &["clear-reply-to", "clear-attachments"],
    )?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue edit --id <id> [--text <text>] [--to @<bot>,...] [--reply-to <seq> | --clear-reply-to] [--attachment <json>... | --clear-attachments]"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("edit queued messages")?;
    require(a.get("id"), "--id")?;
    let store = open_store()?;
    let existing = load_scoped(&store, scope, a.get("id"))?;
    let mut obj = existing.content.as_object().cloned().unwrap_or_default();
    if let Some(text) = a.values.get("text") {
        obj.insert("text".into(), json!(text));
    }
    apply_reply_and_attachments(&mut obj, &a)?;
    let new_targets = a
        .values
        .get("to")
        .map(|to| -> Result<Vec<String>> {
            let (_, bots, mentions) =
                resolve_targets(&store, scope, &existing.scope_id, &existing.author, to)?;
            if mentions.is_empty() {
                obj.remove("mentions");
            } else {
                obj.insert("mentions".into(), json!(mentions));
            }
            Ok(bots)
        })
        .transpose()?;
    let empty_text = obj
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty();
    let has_files = obj
        .get("attachments")
        .and_then(Value::as_array)
        .is_some_and(|v| !v.is_empty());
    if empty_text && !has_files {
        bail!("queued message must have non-empty text or at least one attachment");
    }
    print_json(&store.update_staged_message(
        &existing.id,
        Some(&Value::Object(obj)),
        new_targets.as_deref(),
    )?)
}

fn parse_id_cmd(
    scope: QueueScope,
    raw: &[String],
    cmd: &str,
    action: &str,
) -> Result<Option<(Store, StagedMessage)>> {
    let a = parse(raw, &["id"], &[])?;
    if a.help(&format!(
        "Usage: tearoom {} queue {cmd} --id <id>",
        scope.as_str()
    )) {
        return Ok(None);
    }
    a.no_positional()?;
    refuse_worker(action)?;
    require(a.get("id"), "--id")?;
    let store = open_store()?;
    let existing = load_scoped(&store, scope, a.get("id"))?;
    Ok(Some((store, existing)))
}

fn remove(scope: QueueScope, raw: &[String]) -> Result<()> {
    let Some((store, existing)) = parse_id_cmd(scope, raw, "remove", "remove queued messages")?
    else {
        return Ok(());
    };
    let removed = store.cancel_staged_message(&existing.id)?;
    print_json(&json!({"id": removed.id, "removed": true, "message": removed}))
}

fn send_now(scope: QueueScope, raw: &[String]) -> Result<()> {
    let Some((store, existing)) =
        parse_id_cmd(scope, raw, "send-now", "send queued messages immediately")?
    else {
        return Ok(());
    };
    let popped = store.send_now_staged_message(&existing.id)?;
    if !popped.staged.target_bots.is_empty() {
        let seq = popped.record.seq;
        super::service::activate(store.root()).with_context(|| {
            format!("Record e{seq} is saved but the local service did not start")
        })?;
    }
    let delivered = deliver_follow_up(&store, scope, &popped.staged);
    print_json(
        &json!({"id": popped.staged.id, "record": popped.record, "followUpDelivered": delivered}),
    )
}

fn resume(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(raw, &[flag, "bot"], &[])?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue resume --{flag} <{flag}> [--bot <bot>]"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("resume queued messages")?;
    require(a.get(flag), &format!("--{flag}"))?;
    let store = open_store()?;
    let resumed =
        store.resume_staged_scope(scope, a.get(flag), a.values.get("bot").map(String::as_str))?;
    if resumed > 0 {
        let _ = super::service::activate(store.root());
    }
    print_json(&json!({"resumed": resumed}))
}

fn deliver_follow_up(store: &Store, scope: QueueScope, staged: &StagedMessage) -> usize {
    if staged.target_bots.is_empty() {
        return 0;
    }
    let res = super::hc_runtime(store).and_then(|runtime| match scope {
        QueueScope::Project => {
            follow_up::deliver_project(store, &runtime, &staged.scope_id, &staged.target_bots)
        }
        QueueScope::Task => {
            let task = store.resolve_task(&staged.scope_id)?;
            follow_up::deliver_task(store, &runtime, &task, &staged.target_bots)
        }
    });
    res.unwrap_or_else(|err| {
        eprintln!("follow-up not delivered: {err:#}");
        0
    })
}

fn load_scoped(store: &Store, scope: QueueScope, id: &str) -> Result<StagedMessage> {
    let msg = store
        .get_staged_message(id)?
        .ok_or_else(|| anyhow!("staged message {id:?} not found"))?;
    if msg.scope_type != scope {
        bail!(
            "staged message {id:?} belongs to a {}, not a {}",
            msg.scope_type.as_str(),
            scope.as_str()
        );
    }
    Ok(msg)
}
