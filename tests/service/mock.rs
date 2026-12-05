//! The mock Agent (tests/mock/mock_agent.py) as the story journeys drive it:
//! a Bot whose command runs it, and the Room read back through the CLI as JSON.

use std::process::Output;

use serde_json::Value;

use super::ServiceSandbox;

/// A Bot named `name` that runs the mock Agent in the given `role`
/// (`worker` | `coordinator`) and reading of the Bot guide (`guide` |
/// `literal`); returns its id.
pub(super) fn bot(sb: &ServiceSandbox, name: &str, role: &str, style: &str) -> String {
    let agent = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mock/mock_agent.py");
    let created = sb.success(&[
        "bot",
        "create",
        "--name",
        name,
        "--command",
        "/usr/bin/python3",
        "--arg",
        agent,
        "--arg",
        role,
        "--arg",
        style,
    ]);
    json(&created)["id"].as_str().unwrap().to_owned()
}

/// The one JSON value a CLI call printed.
pub(super) fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "not JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// The JSON Lines a CLI call printed.
pub(super) fn jsonl(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// A Room's Records, oldest first.
pub(super) fn records(sb: &ServiceSandbox, room: &str) -> Vec<Value> {
    jsonl(&sb.success(&["read", "--room", room]))
}

/// A Record's text: a structured Record keeps it under `text`; an unaddressed
/// plain Record is stored as a bare string.
pub(super) fn text_of(record: &Value) -> &str {
    match &record["content"] {
        Value::String(text) => text,
        content => content["text"].as_str().unwrap_or(""),
    }
}
