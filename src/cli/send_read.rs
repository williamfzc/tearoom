//! `tearoom send` and `tearoom read` commands at the CLI boundary.
use super::{open_store, parse, print_json};
use crate::collab::{message_content, Message, RecordRef};
use crate::core::{escape_json, AppendRequest, OWNER_AUTHOR, RUNTIME_AUTHOR};
use crate::mentions::parse_send_mentions;
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::json;

pub(super) fn send_command(args: &[String]) -> Result<()> {
    let args = parse(
        args,
        &[
            "room",
            "text",
            "json",
            "as",
            "to",
            "reply-to",
            "progress",
            "idempotency-key",
        ],
        &[],
    )?;
    if args.help("Usage: tearoom send --room <room> (--text <text> | --json <json>) [--as <author>] [--to @<bot|owner>,...] [--reply-to <room>#<seq>] [--progress <waiting|delivered|canceled|reopened>] [--idempotency-key <key>]") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let has_text = args.values.contains_key("text");
    let has_json = args.values.contains_key("json");
    if has_text == has_json {
        bail!("provide exactly one of --text or --json");
    }
    let store = open_store()?;
    let room = store.resolve_room(room_ref)?;
    let author = resolve_author(&store, args.values.get("as").map(String::as_str))?;
    let key = args.get("idempotency-key");

    let mut wakes_bots = false;
    let content = if has_json {
        if args.values.contains_key("to")
            || args.values.contains_key("reply-to")
            || args.values.contains_key("progress")
        {
            bail!("--json cannot be combined with --to, --reply-to, or --progress");
        }
        let raw = args.get("json");
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) {
            if let Some(serde_json::Value::Array(m)) = map.get("mentions") {
                wakes_bots = m.iter().any(|v| {
                    v.as_str()
                        .is_some_and(|s| !s.is_empty() && s != OWNER_AUTHOR)
                });
            }
        }
        raw.to_owned()
    } else {
        let text = args.get("text");
        if let Some(progress) = args.values.get("progress") {
            if room.parent.is_none() {
                bail!("--progress is only valid on child task Rooms");
            }
            if args.values.contains_key("to") {
                bail!("--progress cannot be combined with --to");
            }
            if text.trim().is_empty() {
                bail!("--progress requires non-blank --text");
            }
            if !matches!(
                progress.as_str(),
                "waiting" | "delivered" | "canceled" | "reopened"
            ) {
                bail!("invalid --progress {progress:?}; expected waiting, delivered, canceled, or reopened");
            }
            escape_json(serde_json::to_string(&json!({
                "text": text,
                "room_progress": progress,
            }))?)
        } else {
            let mentions = match args.values.get("to") {
                Some(raw) => {
                    let parsed = parse_send_mentions(raw).map_err(|e| anyhow!(e))?;
                    if parsed.is_empty() {
                        bail!("--to cannot be empty");
                    }
                    let mut ids = Vec::with_capacity(parsed.len());
                    for token in parsed {
                        if token == OWNER_AUTHOR {
                            ids.push(OWNER_AUTHOR.to_owned());
                            continue;
                        }
                        let bot = store.resolve_bot(&token)?;
                        if !room.roster.iter().any(|id| id == &bot.id) {
                            bail!("bot {:?} is not on Room {:?} roster", bot.name, room.title);
                        }
                        wakes_bots = true;
                        ids.push(bot.id);
                    }
                    ids
                }
                None => Vec::new(),
            };
            let reply_to = match args.values.get("reply-to") {
                Some(raw) => Some(parse_reply_ref(&store, raw)?),
                None => None,
            };
            if mentions.is_empty() && reply_to.is_none() {
                escape_json(serde_json::to_string(text)?)
            } else {
                message_content(&Message {
                    text: text.to_owned(),
                    mentions,
                    reply_to,
                })?
            }
        }
    };

    let record = store.append(
        &room.id,
        AppendRequest {
            author: &author,
            content: &content,
            idempotency_key: key,
            allow_runtime_author: false,
        },
    )?;
    if wakes_bots {
        super::service::activate(store.root())?;
    }
    print_json(&record)
}

pub(super) fn read_command(args: &[String]) -> Result<()> {
    let args = parse(args, &["room", "after", "tail"], &[])?;
    if args.help("Usage: tearoom read --room <room> [--after e<seq>] [--tail <n>]") {
        return Ok(());
    }
    args.no_positional()?;
    let room_ref = args.get("room").trim();
    if room_ref.is_empty() {
        bail!("--room is required");
    }
    let after = match args.values.get("after") {
        Some(raw) => {
            let num = raw.strip_prefix('e').unwrap_or(raw);
            num.parse::<u64>()
                .map_err(|_| anyhow!("invalid --after boundary {raw:?}"))?
        }
        None => 0,
    };
    let tail = match args.values.get("tail") {
        Some(raw) => Some(
            raw.parse::<usize>()
                .map_err(|_| anyhow!("invalid --tail count {raw:?}"))?,
        ),
        None => None,
    };
    let store = open_store()?;
    for record in store.read(room_ref, after, tail)? {
        print_json(&record)?;
    }
    Ok(())
}

fn resolve_author(store: &Store, flag: Option<&str>) -> Result<String> {
    let env_actor = std::env::var("TEAROOM_ACTOR").ok();
    let candidate = match flag {
        Some(raw) => raw.trim(),
        None => match env_actor.as_deref() {
            Some(raw) => raw.trim(),
            None => return Ok(OWNER_AUTHOR.to_owned()),
        },
    };
    if candidate.is_empty() {
        bail!("author cannot be empty");
    }
    if candidate == OWNER_AUTHOR {
        return Ok(OWNER_AUTHOR.to_owned());
    }
    if candidate == RUNTIME_AUTHOR {
        bail!("author \"tearoom\" is reserved for runtime state events");
    }
    Ok(store.resolve_bot(candidate)?.id)
}

fn parse_reply_ref(store: &Store, raw: &str) -> Result<RecordRef> {
    let Some((room_part, seq_part)) = raw.rsplit_once('#') else {
        bail!("invalid --reply-to {raw:?}; expected <room>#<seq>");
    };
    let seq: u64 = seq_part
        .parse()
        .map_err(|_| anyhow!("invalid sequence number in --reply-to {raw:?}"))?;
    if seq == 0 {
        bail!("--reply-to sequence must be positive");
    }
    let room = store.resolve_room(room_part)?;
    Ok(RecordRef { room: room.id, seq })
}
