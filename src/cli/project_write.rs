//! The Project write path. `project send` resolves the author, recipients,
//! reply links, and wake clauses into their stored shape before one append.
use super::agent::resolve_agent_command;
use super::{
    author, open_store, parse, parse_ack_up_to, parse_seq, print_record_with_ack, refuse_worker,
    require, split_refs,
};
use crate::collab::{
    follow_up, validate_ask_object, wake_payload::check_payload, wake_records::project_open_wakes,
    wake_validation::validate_wake_clause,
};
use crate::core::{AppendRequest, Project, OWNER_AUTHOR};
use crate::store::{attachments, Store};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};

pub(super) fn send(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &[
            "project",
            "text",
            "json",
            "as",
            "to",
            "reply-to",
            "idempotency-key",
            "attachment",
            "ack-up-to",
        ],
        &["quiet", "cancel", "follow-up"],
    )?;
    if a.help("Usage: tearoom project send --project <project> (--text <text> | --json <json>) [--as <author>] [--to @<bot|owner>,...] [--quiet] [--follow-up] [--reply-to <seq> [--cancel]] [--attachment <json>] [--idempotency-key <key>] [--ack-up-to <inbox-seq>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("send Project messages")?;
    require(a.get("project"), "--project")?;
    let text_form = a.values.contains_key("text");
    if text_form == a.values.contains_key("json") {
        bail!("provide exactly one of --text or --json");
    }
    let cancel = a.switches.contains("cancel");
    let reply = if a.get("reply-to").is_empty() {
        None
    } else {
        let seq = parse_seq(a.get("reply-to"))?;
        anyhow::ensure!(seq > 0, "--reply-to must name a positive sequence");
        Some(seq)
    };
    if !text_form {
        for flag in ["to", "reply-to", "quiet", "cancel", "attachment"] {
            if a.switches.contains(flag)
                || a.values.contains_key(flag)
                || a.repeated.contains_key(flag)
            {
                bail!("--json cannot be combined with --{flag}");
            }
        }
    } else {
        if a.get("text").trim().is_empty() && !a.repeated.contains_key("attachment") {
            require(a.get("text"), "--text")?;
        }
        if cancel && reply.is_none() {
            bail!("--cancel needs --reply-to naming the wake it ends");
        }
        if cancel && a.values.contains_key("to") {
            bail!("--cancel cannot be combined with --to: a cancel wakes nobody");
        }
    }

    let store = open_store()?;
    let project = store.resolve_project(a.get("project"))?;
    let author = author(&store, a.values.get("as").map(String::as_str))?;
    let ack_up_to = parse_ack_up_to(&author, a.values.get("ack-up-to").map(String::as_str))?;
    let (content, wakes_bots) = if text_form {
        text_form_content(&store, &project, &author, &a, reply, cancel)?
    } else {
        json_form_content(&store, &project, &author, a.get("json"))?
    };
    let record = store.append_project(
        &project.id,
        AppendRequest {
            author: &author,
            content: &content,
            idempotency_key: a.get("idempotency-key"),
            allow_runtime_author: false,
        },
    )?;
    if wakes_bots {
        super::service::activate(store.root()).with_context(|| {
            format!(
                "Record e{} is saved but the local service did not start",
                record.seq
            )
        })?;
    }
    // Delivery intent, not stored state: the Record above is already durable.
    if a.switches.contains("follow-up") {
        let bots = follow_up::project_recipients(&content);
        if !bots.is_empty() {
            if let Err(error) = super::hc_runtime(&store).and_then(|runtime| {
                follow_up::deliver_project(&store, &runtime, &project.id, &bots)
            }) {
                eprintln!("follow-up not delivered: {error:#}");
            }
        }
    }
    let ack = ack_up_to.map(|seq| (project.id.as_str(), seq));
    print_record_with_ack(&store, &author, &record, ack)
}

/// `--text`: a plain note is stored as a JSON string; a message that
/// addresses somebody, replies, or cancels is an object.
fn text_form_content(
    store: &Store,
    project: &Project,
    author: &str,
    a: &super::Args,
    reply: Option<u64>,
    cancel: bool,
) -> Result<(String, bool)> {
    let text = a.get("text");
    let mut object = Map::new();
    object.insert("text".into(), json!(text));
    let attached = a.repeated.get("attachment");
    let refs = attachments::parse_references(attached.map(Vec::as_slice).unwrap_or(&[]))?;
    if !refs.is_empty() {
        object.insert("attachments".into(), serde_json::to_value(refs)?);
    }
    if let Some(seq) = reply {
        object.insert("reply_to".into(), json!(seq));
    }
    let mentions = if cancel {
        object.insert("cancel".into(), Value::Bool(true));
        if let Err(refusal) = check_standing(store, project, author, &object) {
            // A retry may follow the Record that closed the Wake; the Store compares fingerprints.
            if !store.has_project_record_key(&project.id, author, a.get("idempotency-key"))? {
                return Err(refusal);
            }
        }
        Vec::new()
    } else if a.get("to").trim().is_empty() {
        // A 1-Bot Project is direct chat unless the note is made quiet.
        if project.bots.len() == 1 && !a.switches.contains("quiet") && author == OWNER_AUTHOR {
            project.bots.clone()
        } else {
            Vec::new()
        }
    } else {
        recipients(store, project, a.get("to"))?
    };
    if !mentions.is_empty() {
        object.insert("mentions".into(), json!(mentions));
    }
    let wakes_bots = mentions.iter().any(|recipient| recipient != OWNER_AUTHOR);
    let content = if object.len() == 1 {
        serde_json::to_string(text)?
    } else {
        Value::Object(object).to_string()
    };
    Ok((content, wakes_bots))
}

/// `--to`: every Bot named must be on the Project, and nobody is named twice.
fn recipients(store: &Store, project: &Project, raw: &str) -> Result<Vec<String>> {
    let tokens = split_refs(raw);
    if tokens.is_empty() {
        bail!("--to cannot be empty");
    }
    let mut ids = Vec::with_capacity(tokens.len());
    for token in tokens {
        let id = if token.trim_start_matches('@') == OWNER_AUTHOR {
            OWNER_AUTHOR.to_owned()
        } else {
            let bot = store.resolve_bot(token.trim_start_matches('@'))?;
            if !project.bots.contains(&bot.id) {
                bail!("Bot {:?} is not on this Project", bot.name);
            }
            bot.id
        };
        if ids.contains(&id) {
            bail!("recipient {id:?} mentioned more than once");
        }
        ids.push(id);
    }
    Ok(ids)
}

/// `--json`: the payload carries its own shape. A standing Record — a wake or
/// a cancel — is checked against the Project's open wakes; any other object is
/// still refused a reserved event `type`.
pub(super) fn json_form_content(
    store: &Store,
    project: &Project,
    author: &str,
    raw: &str,
) -> Result<(String, bool)> {
    let value: Value = serde_json::from_str(raw).map_err(|e| anyhow!("invalid --json: {e}"))?;
    let Value::Object(mut map) = value else {
        return Ok((value.to_string(), false));
    };
    let standing =
        map.contains_key("wake") || map.contains_key("cancel") || map.contains_key("wake_control");
    if standing {
        check_standing(store, project, author, &map)?;
    } else {
        check_payload(&map, &project.id, &[], &[]).map_err(|e| anyhow!(e.0))?;
    }
    let addresses_owner = map
        .get("mentions")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(OWNER_AUTHOR)));
    if let Some(ask) = map.get("ask") {
        if !addresses_owner {
            bail!("an ask must address @owner in mentions");
        }
        validate_ask_object(ask).map_err(|e| anyhow!("invalid ask: {e}"))?;
    }
    if map.contains_key("wake") {
        let wake = normalized_wake(store, project, author, &map)?;
        map.insert("wake".into(), wake);
    }
    let wakes_bots = map.contains_key("wake")
        || map.contains_key("wake_control")
        || map
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() != Some(OWNER_AUTHOR)));
    Ok((Value::Object(map).to_string(), wakes_bots))
}

/// Resolve a wake's recipients and Task to immutable ids and validate the
/// clause before anything is stored; its text must say what the wait is for.
fn normalized_wake(
    store: &Store,
    project: &Project,
    author: &str,
    map: &Map<String, Value>,
) -> Result<Value> {
    let said = map
        .get("text")
        .and_then(Value::as_str)
        .is_some_and(|t| !t.trim().is_empty());
    if !said {
        bail!("wake: text must say what the wait is for");
    }
    let mut wake = map["wake"]
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("wake must be a JSON object"))?;
    if let Some(reference) = wake.get("task").and_then(Value::as_str) {
        let task = store.resolve_task(reference)?;
        if task.project_id != project.id {
            bail!("Wake Task must belong to this Project");
        }
        wake.insert("task".into(), json!(task.id));
    }
    if let Some(w) = wake.get_mut("worker").and_then(Value::as_object_mut) {
        if w.get("command").is_none() {
            if let Some(agent) = w.get("agent").and_then(Value::as_str).map(str::to_owned) {
                let model = w.get("model").and_then(Value::as_str).unwrap_or("");
                let command = resolve_agent_command(&agent, model)?;
                w.insert("command".into(), json!(command));
            }
        }
    }
    let clause = validate_wake_clause(
        &Value::Object(wake.clone()),
        author,
        &project.bots,
        chrono::Utc::now(),
        &|token: &str| store.resolve_bot(token).ok().map(|b| b.id),
    )
    .map_err(|e| anyhow!(e.to_string()))?;
    wake.insert("to".into(), json!(clause.to));
    Ok(Value::Object(wake))
}

fn check_standing(
    store: &Store,
    project: &Project,
    author: &str,
    map: &Map<String, Value>,
) -> Result<()> {
    let open = project_open_wakes(&store.read_project(&project.id, 0, None)?);
    let now = chrono::Utc::now();
    let unexpired: Vec<u64> = open
        .iter()
        .filter(|w| !w.expired(now))
        .map(|w| w.seq)
        .collect();
    let open: Vec<u64> = open.iter().map(|w| w.seq).collect();
    check_payload(map, &project.id, &unexpired, &open).map_err(|e| anyhow!(e.0))?;
    let may_cancel = author == OWNER_AUTHOR || project.bots.iter().any(|b| b == author);
    if map.contains_key("cancel") && !may_cancel {
        bail!("only the owner or a Bot on this Project may cancel a wake");
    }
    Ok(())
}
