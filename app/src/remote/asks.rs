//! Bounded remote-API projection for open owner asks (legacy options,
//! structured option objects, and multi-question cards).
use serde_json::{json, Map, Value};

const MAX_TEXT_CHARS: usize = 16_384;
const MAX_OPTION_CHARS: usize = 512;

pub(super) fn ask_value(ask: &Value) -> Value {
    let mut out = Map::new();
    out.insert(
        "seq".into(),
        json!(ask.get("seq").and_then(Value::as_u64).unwrap_or(0)),
    );
    out.insert(
        "author".into(),
        json!(ask.get("author").and_then(Value::as_str).unwrap_or("")),
    );
    out.insert(
        "text".into(),
        json!(text_value(ask.get("text").unwrap_or(&Value::Null))),
    );
    out.insert(
        "options".into(),
        json!(option_values(ask.get("options")).unwrap_or_default()),
    );
    if let Some(questions) = question_values(ask.get("questions")) {
        if !questions.is_empty() {
            out.insert("questions".into(), json!(questions));
        }
    }
    Value::Object(out)
}

pub(super) fn text_value(value: &Value) -> String {
    let text = value
        .as_str()
        .or_else(|| value.get("text").and_then(Value::as_str))
        .unwrap_or("");
    text.chars().take(MAX_TEXT_CHARS).collect()
}

pub(super) fn option_values(value: Option<&Value>) -> Option<Vec<Value>> {
    let values = value?.as_array()?;
    Some(
        values
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(json!(text
                    .chars()
                    .take(MAX_OPTION_CHARS)
                    .collect::<String>())),
                Value::Object(map) => {
                    let label: String = map
                        .get("label")
                        .and_then(Value::as_str)?
                        .chars()
                        .take(MAX_OPTION_CHARS)
                        .collect();
                    let mut obj = Map::new();
                    obj.insert("label".into(), json!(label));
                    if let Some(desc) = map.get("description").and_then(Value::as_str) {
                        obj.insert(
                            "description".into(),
                            json!(desc.chars().take(MAX_OPTION_CHARS).collect::<String>()),
                        );
                    }
                    if map.get("recommended").and_then(Value::as_bool) == Some(true) {
                        obj.insert("recommended".into(), json!(true));
                    }
                    Some(Value::Object(obj))
                }
                _ => None,
            })
            .collect(),
    )
}

fn question_values(value: Option<&Value>) -> Option<Vec<Value>> {
    let values = value?.as_array()?;
    Some(
        values
            .iter()
            .filter_map(|item| {
                let obj = item.as_object()?;
                let question: String = obj
                    .get("question")
                    .and_then(Value::as_str)?
                    .chars()
                    .take(MAX_TEXT_CHARS)
                    .collect();
                let mut out = Map::new();
                out.insert("question".into(), json!(question));
                if let Some(options) = option_values(obj.get("options")) {
                    out.insert("options".into(), json!(options));
                }
                Some(Value::Object(out))
            })
            .collect(),
    )
}
