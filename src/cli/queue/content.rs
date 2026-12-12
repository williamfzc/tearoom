//! Content construction and recipient resolution for `tearoom <project|task> queue`.
use crate::cli::{parse_seq, split_refs, Args};
use crate::core::OWNER_AUTHOR;
use crate::store::attachments;
use crate::store::staged_queue::QueueScope;
use crate::store::Store;
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};

pub(super) fn build_content(a: &Args, mentions: &[String]) -> Result<Value> {
    let mut obj = Map::new();
    obj.insert("text".into(), json!(a.get("text")));
    apply_reply_and_attachments(&mut obj, a)?;
    if !mentions.is_empty() {
        obj.insert("mentions".into(), json!(mentions));
    }
    Ok(Value::Object(obj))
}

pub(super) fn apply_reply_and_attachments(obj: &mut Map<String, Value>, a: &Args) -> Result<()> {
    if a.switches.contains("clear-reply-to") {
        obj.remove("reply_to");
    } else if !a.get("reply-to").is_empty() {
        let seq = parse_seq(a.get("reply-to"))?;
        if seq == 0 {
            bail!("--reply-to must name a positive sequence");
        }
        obj.insert("reply_to".into(), json!(seq));
    }
    if a.switches.contains("clear-attachments") {
        obj.remove("attachments");
    } else if let Some(attached) = a.repeated.get("attachment") {
        let refs = attachments::parse_references(attached)?;
        if refs.is_empty() {
            obj.remove("attachments");
        } else {
            obj.insert("attachments".into(), serde_json::to_value(refs)?);
        }
    }
    Ok(())
}

pub(super) fn resolve_targets(
    store: &Store,
    scope: QueueScope,
    scope_ref: &str,
    actor: &str,
    to_raw: &str,
) -> Result<(String, Vec<String>, Vec<String>)> {
    let raw_tokens = split_refs(to_raw);
    let resolve_list = |roster: Option<&[String]>| -> Result<Vec<String>> {
        let mut out = Vec::new();
        for tok in &raw_tokens {
            let t = tok.trim().trim_start_matches('@');
            let id = if t.eq_ignore_ascii_case(OWNER_AUTHOR) {
                OWNER_AUTHOR.to_owned()
            } else {
                let bot = store.resolve_bot(t)?;
                if let Some(r) = roster {
                    if !r.contains(&bot.id) {
                        bail!("Bot {:?} is not on Project roster", bot.name);
                    }
                }
                bot.id
            };
            if !out.contains(&id) {
                out.push(id);
            }
        }
        Ok(out)
    };
    match scope {
        QueueScope::Project => {
            let p = store.resolve_project(scope_ref)?;
            let mentions = if raw_tokens.is_empty() {
                p.bots
                    .iter()
                    .filter(|id| id.as_str() != actor)
                    .cloned()
                    .collect()
            } else {
                resolve_list(Some(&p.bots))?
            };
            let bots = mentions
                .iter()
                .filter(|id| id.as_str() != OWNER_AUTHOR)
                .cloned()
                .collect();
            Ok((p.id, bots, mentions))
        }
        QueueScope::Task => {
            let t = store.resolve_task(scope_ref)?;
            let mentions = resolve_list(None)?;
            let mut bots = t.assignees.clone();
            for id in mentions.iter().filter(|id| id.as_str() != OWNER_AUTHOR) {
                if !bots.contains(id) {
                    bots.push(id.clone());
                }
            }
            bots.retain(|id| id != actor);
            Ok((t.id, bots, mentions))
        }
    }
}
