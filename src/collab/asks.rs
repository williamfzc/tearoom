//! Read projection of open owner asks from immutable Project or Task Records.

use crate::core::{Record, OWNER_AUTHOR, RUNTIME_AUTHOR};
use serde_json::{json, Value};

/// Project asks carry an explicit `ask` object. Addressing the owner alone
/// delivers an ordinary message.
pub fn project_open_asks(records: &[Record]) -> Vec<Value> {
    open_asks(records, true)
}

/// Asks a Task holds open: comment Records addressing `owner`, each cleared by
/// an owner reply naming it, or by an owner comment that names nothing and so
/// clears the latest one.
pub fn task_open_asks(records: &[Record]) -> Vec<Value> {
    open_asks(records, false)
}

fn open_asks(records: &[Record], require_ask_object: bool) -> Vec<Value> {
    let mut open: Vec<Value> = Vec::new();
    for record in records {
        let Ok(value) = serde_json::from_str::<Value>(record.content.get()) else {
            continue;
        };
        let kind = value.get("type").and_then(Value::as_str);
        if record.author == RUNTIME_AUTHOR
            || value.get("wake").is_some()
            || matches!(kind, Some("task_status") | Some("wake_event"))
            || kind.is_some_and(|k| k.starts_with("worker_"))
        {
            continue;
        }
        if record.author == OWNER_AUTHOR {
            match value.get("reply_to").and_then(Value::as_u64) {
                Some(seq) => open.retain(|ask| ask["seq"].as_u64() != Some(seq)),
                None => {
                    open.pop();
                }
            }
            continue;
        }
        let addresses_owner = value
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(OWNER_AUTHOR)));
        if addresses_owner
            && (!require_ask_object || value.get("ask").is_some_and(Value::is_object))
        {
            open.push(json!({
                "seq": record.seq,
                "author": record.author,
                "text": value["text"],
                "options": value["ask"]["options"],
            }));
        }
    }
    open
}
