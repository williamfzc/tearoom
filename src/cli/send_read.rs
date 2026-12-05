//! `tearoom send` and `tearoom read` commands at the CLI boundary: the one
//! write path every interface reaches the Store through, so a wake, a cancel,
//! and a reserved event type are refused here for CLI and desktop alike.
use super::{open_store, parse, print_json};
use crate::collab::wake_payload::check_payload;
use crate::collab::wake_records::project_open_wakes;
use crate::collab::{message_content, wake_validation, Message, RecordRef};
use crate::core::{escape_json, AppendRequest, Room, OWNER_AUTHOR, RUNTIME_AUTHOR};
use crate::mentions::parse_send_mentions;
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};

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
        &["cancel"],
    )?;
    if args.help("Usage: tearoom send --room <room> (--text <text> | --json <json>) [--as <author>] [--to @<bot|owner>,...] [--reply-to <room>#<seq> [--cancel]] [--progress <waiting|delivered|canceled|reopened>] [--idempotency-key <key>]") {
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
            || args.switches.contains("cancel")
        {
            bail!("--json cannot be combined with --to, --reply-to, --progress, or --cancel");
        }
        let raw = args.get("json");
        match serde_json::from_str::<serde_json::Value>(raw) {
            // A wake or a cancel is checked against the Room's open wakes and
            // the caller's author before anything is stored, and a wake's
            // `wake.to` is rewritten to resolved Bot ids (Bots can be
            // renamed; ids cannot).
            Ok(Value::Object(mut map))
                if map.contains_key("wake") || map.contains_key("cancel") =>
            {
                check_standing(&store, &room, &author, &map)?;
                if map.contains_key("wake") {
                    // The text is what the Room shows while the wake is open
                    // and what a firing says; a blank one says nothing to wait
                    // for.
                    let said = map
                        .get("text")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .is_some_and(|text| !text.is_empty());
                    if !said {
                        bail!("wake: text must say what the wait is for");
                    }
                    let clause = wake_validation::validate_wake_clause(
                        &map["wake"],
                        &author,
                        &room.roster,
                        chrono::Utc::now(),
                        &|token: &str| store.resolve_bot(token).ok().map(|bot| bot.id),
                    )
                    .map_err(|refusal| anyhow!(refusal.to_string()))?;
                    map["wake"]["to"] = json!(clause.to);
                    // A wake is in-flight work the service owns; a cancel
                    // wakes nobody, and the next tick ends what it named.
                    wakes_bots = true;
                }
                serde_json::to_string(&map)?
            }
            Ok(Value::Object(map)) => {
                // No standing Record in it, so the open wakes do not matter;
                // a reserved event type still does.
                check_payload(&map, &room.id, &[], &[]).map_err(|refusal| anyhow!(refusal.0))?;
                if let Some(Value::Array(m)) = map.get("mentions") {
                    wakes_bots = m.iter().any(|v| {
                        v.as_str()
                            .is_some_and(|s| !s.is_empty() && s != OWNER_AUTHOR)
                    });
                }
                raw.to_owned()
            }
            _ => raw.to_owned(),
        }
    } else {
        let text = args.get("text");
        let cancel = args.switches.contains("cancel");
        if let Some(progress) = args.values.get("progress").filter(|_| !cancel) {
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
        } else if cancel {
            // Ending a standing Record is an explicit act: `--cancel` says
            // it, and `--reply-to` names the wake. A plain reply ends nothing.
            let Some(raw) = args.values.get("reply-to") else {
                bail!("--cancel needs --reply-to naming the wake it ends");
            };
            if args.values.contains_key("to") {
                bail!("--cancel cannot be combined with --to: a cancel wakes nobody");
            }
            if args.values.contains_key("progress") {
                bail!("--cancel cannot be combined with --progress");
            }
            let target = parse_reply_ref(&store, raw)?;
            let map = Map::from_iter([
                ("text".to_owned(), json!(text)),
                ("reply_to".to_owned(), json!(target)),
                ("cancel".to_owned(), Value::Bool(true)),
            ]);
            check_standing(&store, &room, &author, &map)?;
            escape_json(serde_json::to_string(&Value::Object(map))?)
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

/// What a wake or a cancel needs beyond its shape (docs/architecture/wakes.md):
/// the Room's open wakes — only unexpired ones fill the cap, while any open
/// wake, an expired one included, is a valid cancel target, since the scheduler
/// alone closes them — and, to cancel, the right to end one: the owner's or a
/// roster Bot's. The projection trusts the Record from then on.
fn check_standing(
    store: &Store,
    room: &Room,
    author: &str,
    map: &Map<String, Value>,
) -> Result<()> {
    let now = chrono::Utc::now();
    let open = project_open_wakes(&store.read(&room.id, 0, None)?);
    let unexpired: Vec<u64> = open
        .iter()
        .filter(|w| !w.expired(now))
        .map(|w| w.seq)
        .collect();
    let open: Vec<u64> = open.iter().map(|w| w.seq).collect();
    check_payload(map, &room.id, &unexpired, &open).map_err(|refusal| anyhow!(refusal.0))?;
    if map.contains_key("cancel")
        && author != OWNER_AUTHOR
        && !room.roster.iter().any(|id| id == author)
    {
        bail!("only the owner or a Bot on the Room roster may cancel a wake");
    }
    Ok(())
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
