//! Read projection and validation of owner asks from immutable Project or Task Records.

use crate::core::{Record, OWNER_AUTHOR, RUNTIME_AUTHOR};
use serde_json::{json, Map, Value};

/// Validate an `ask` payload before persisting it. Accepts `{}` (open-ended),
/// `{"options": [...]}` (strings or `{label, description?, recommended?}`),
/// and/or `{"questions": [{"question": "...", "options"?: [...]}]}`.
pub fn validate_ask_object(ask: &Value) -> Result<(), String> {
    let Some(obj) = ask.as_object() else {
        return Err("ask must be a JSON object".into());
    };
    if let Some(options) = obj.get("options") {
        validate_options(options, "ask.options")?;
    }
    if let Some(questions) = obj.get("questions") {
        let Some(items) = questions.as_array() else {
            return Err("ask.questions must be a JSON array".into());
        };
        if items.is_empty() {
            return Err("ask.questions cannot be empty".into());
        }
        for (idx, item) in items.iter().enumerate() {
            let Some(q) = item.as_object() else {
                return Err(format!("ask.questions[{idx}] must be an object"));
            };
            let text = q.get("question").and_then(Value::as_str).unwrap_or("");
            if text.trim().is_empty() {
                return Err(format!(
                    "ask.questions[{idx}].question must be a non-empty string"
                ));
            }
            if let Some(opts) = q.get("options") {
                validate_options(opts, &format!("ask.questions[{idx}].options"))?;
            }
        }
    }
    Ok(())
}

fn validate_options(options: &Value, path: &str) -> Result<(), String> {
    let Some(items) = options.as_array() else {
        return Err(format!("{path} must be a JSON array"));
    };
    for (idx, item) in items.iter().enumerate() {
        match item {
            Value::String(label) => {
                if label.trim().is_empty() {
                    return Err(format!("{path}[{idx}] cannot be empty"));
                }
            }
            Value::Object(map) => {
                let label = map.get("label").and_then(Value::as_str).unwrap_or("");
                if label.trim().is_empty() {
                    return Err(format!("{path}[{idx}].label must be a non-empty string"));
                }
                if let Some(desc) = map.get("description") {
                    if !desc.is_string() {
                        return Err(format!("{path}[{idx}].description must be a string"));
                    }
                }
                if let Some(rec) = map.get("recommended") {
                    if !rec.is_boolean() {
                        return Err(format!("{path}[{idx}].recommended must be a boolean"));
                    }
                }
            }
            _ => {
                return Err(format!(
                    "{path}[{idx}] must be a string or an option object with a label"
                ));
            }
        }
    }
    Ok(())
}

/// Project asks carry an explicit `ask` object. Addressing the owner alone
/// delivers an ordinary message.
/// Asks a Project holds open: structured `ask` Records addressing `owner`,
/// cleared only by an Owner Record carrying `reply_to` naming the ask's seq.
pub fn project_open_asks(records: &[Record]) -> Vec<Value> {
    open_asks(records, true)
}

/// Asks a Task holds open: comment Records addressing `owner`. Structured `ask`
/// cards require an explicit Owner `reply_to`; legacy unstructured `@owner`
/// comments also clear on an unreferenced Owner comment when at the top of the
/// stack (never crossing over a structured card).
pub fn task_open_asks(records: &[Record]) -> Vec<Value> {
    open_asks(records, false)
}

fn open_asks(records: &[Record], require_ask_object: bool) -> Vec<Value> {
    let mut open: Vec<(Value, bool)> = Vec::new();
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
                Some(seq) => open.retain(|(ask, _)| ask["seq"].as_u64() != Some(seq)),
                None => {
                    if open.last().is_some_and(|(_, structured)| !structured) {
                        open.pop();
                    }
                }
            }
            continue;
        }
        let addresses_owner = value
            .get("mentions")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(OWNER_AUTHOR)));
        let is_structured = value.get("ask").is_some_and(Value::is_object);
        if addresses_owner && (!require_ask_object || is_structured) {
            let mut item = Map::new();
            item.insert("seq".into(), json!(record.seq));
            item.insert("author".into(), json!(record.author));
            item.insert("text".into(), value["text"].clone());
            item.insert("options".into(), value["ask"]["options"].clone());
            if let Some(questions) = value["ask"]
                .get("questions")
                .filter(|q| q.as_array().is_some_and(|a| !a.is_empty()))
            {
                item.insert("questions".into(), questions.clone());
            }
            open.push((Value::Object(item), is_structured));
        }
    }
    open.into_iter().map(|(ask, _)| ask).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;

    fn rec(seq: u64, author: &str, body: Value) -> Record {
        Record {
            seq,
            scope_id: "proj-1".into(),
            at: "2026-12-12T00:00:00Z".into(),
            author: author.into(),
            content: RawValue::from_string(body.to_string()).unwrap(),
        }
    }

    #[test]
    fn validates_legacy_structured_and_multi_question_asks() {
        assert!(validate_ask_object(&json!({})).is_ok());
        assert!(validate_ask_object(&json!({"options": ["A", "B"]})).is_ok());
        assert!(validate_ask_object(&json!({
            "options": [
                {"label": "Canary", "description": "Safer", "recommended": true},
                {"label": "All"}
            ]
        }))
        .is_ok());
        assert!(validate_ask_object(&json!({
            "questions": [
                {"question": "Scope?", "options": [{"label": "Canary", "recommended": true}]},
                {"question": "Keep flag?", "options": ["Yes", "No"]}
            ]
        }))
        .is_ok());
        assert!(validate_ask_object(&json!("bad")).is_err());
        assert!(validate_ask_object(&json!({"options": [""]})).is_err());
        assert!(validate_ask_object(&json!({"options": [{"label": ""}]})).is_err());
        assert!(validate_ask_object(&json!({"questions": []})).is_err());
        assert!(validate_ask_object(&json!({"questions": [{"question": ""}]})).is_err());
    }

    #[test]
    fn projects_structured_options_and_multi_questions() {
        let records = vec![rec(
            1,
            "bot-1",
            json!({
                "text": "Two choices:",
                "mentions": ["owner"],
                "ask": {
                    "questions": [
                        {"question": "Rollout?", "options": [{"label": "Canary", "recommended": true}]}
                    ]
                }
            }),
        )];
        let asks = project_open_asks(&records);
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0]["questions"][0]["question"], "Rollout?");
        assert_eq!(asks[0]["questions"][0]["options"][0]["recommended"], true);
    }

    #[test]
    fn structured_asks_survive_unrelated_owner_messages_and_close_only_on_explicit_reply_to() {
        let records = vec![
            rec(
                10,
                "bot-1",
                json!({
                    "text": "Add runtime panel?",
                    "mentions": ["owner"],
                    "ask": {"options": ["Yes", "No"]}
                }),
            ),
            rec(
                11,
                "owner",
                json!({"text": "Unrelated bug report without reply_to", "mentions": ["bot-1"]}),
            ),
            rec(
                12,
                "bot-1",
                json!({
                    "text": "Second decision?",
                    "mentions": ["owner"],
                    "ask": {"options": ["A", "B"]}
                }),
            ),
            // Non-owner reply_to and bogus reply_to must not close anything.
            rec(13, "bot-1", json!({"text": "note", "reply_to": 10})),
            rec(14, "owner", json!({"text": "wrong ref", "reply_to": 999})),
        ];
        let asks = project_open_asks(&records);
        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0]["seq"], 10);
        assert_eq!(asks[1]["seq"], 12);

        // Explicit skip or answer with reply_to closes only the targeted ask.
        let mut with_skip = records.clone();
        with_skip.push(rec(
            15,
            "owner",
            json!({"text": "Skipped", "reply_to": 10, "quiet": true, "ask_action": "skip"}),
        ));
        let asks = project_open_asks(&with_skip);
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0]["seq"], 12);
    }

    #[test]
    fn task_mixed_stack_closes_top_legacy_ask_without_crossing_structured_card() {
        let records = vec![
            rec(
                1,
                "bot-1",
                json!({"text": "Legacy question?", "mentions": ["owner"]}),
            ),
            rec(
                2,
                "bot-1",
                json!({
                    "text": "Structured card?",
                    "mentions": ["owner"],
                    "ask": {"options": ["Go", "Hold"]}
                }),
            ),
            // Unreferenced owner comment must not close #2 nor jump past #2 to close #1.
            rec(3, "owner", json!({"text": "Side note without reply_to"})),
        ];
        let asks = task_open_asks(&records);
        assert_eq!(asks.len(), 2);
        assert_eq!(asks[0]["seq"], 1);
        assert_eq!(asks[1]["seq"], 2);

        // Closing #2 explicitly leaves #1 on top; a subsequent unreferenced owner reply closes #1.
        let mut cleared = records.clone();
        cleared.push(rec(4, "owner", json!({"text": "Go", "reply_to": 2})));
        cleared.push(rec(5, "owner", json!({"text": "Answered legacy question"})));
        assert!(task_open_asks(&cleared).is_empty());
    }

    #[test]
    fn explicit_ask_action_skip_clears_both_project_and_task_open_asks() {
        let records = vec![
            rec(
                1,
                "bot-1",
                json!({
                    "text": "Proceed?",
                    "mentions": ["owner"],
                    "ask": {"options": ["Yes", "No"]}
                }),
            ),
            rec(
                2,
                "owner",
                json!({"text": "Skipped", "reply_to": 1, "quiet": true, "ask_action": "skip"}),
            ),
        ];
        assert!(project_open_asks(&records).is_empty());
        assert!(task_open_asks(&records).is_empty());
    }
}
