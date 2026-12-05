//! Room collaboration runtime: Bot homes, progress projection, hc panels,
//! dispatch, and the recipe an outside process follows to reach a Room.
pub mod bot_home;
pub mod dispatch;
pub mod progress;
pub mod runtime;
pub mod wake_payload;
pub mod wake_records;
pub mod wake_validation;
pub mod wakes;

use crate::core::escape_json;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Message {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<RecordRef>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecordRef {
    pub room: String,
    pub seq: u64,
}

pub fn message_content(message: &Message) -> Result<String> {
    Ok(escape_json(serde_json::to_string(message)?))
}

pub fn preview_text(content: &impl serde::ser::Serialize) -> String {
    match serde_json::to_value(content) {
        Ok(serde_json::Value::String(text)) => text,
        Ok(serde_json::Value::Object(map)) => match map.get("text") {
            Some(serde_json::Value::String(text)) => text.clone(),
            _ => "[data]".into(),
        },
        _ => "[data]".into(),
    }
}

pub struct TerminalReport<'a> {
    pub state: Option<&'a str>,
    pub msg: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub progress: &'a serde_json::Value,
    pub reported: bool,
}

pub fn terminal_report(terminal: &serde_json::Value) -> TerminalReport<'_> {
    let report = &terminal["status"];
    TerminalReport {
        state: report["state"].as_str().or_else(|| report.as_str()),
        msg: report["msg"].as_str(),
        kind: report["kind"].as_str(),
        progress: &report["progress"],
        reported: terminal["reported"] == true,
    }
}

/// The stable label naming this workspace's terminals, so terminal cleanup
/// never crosses workspaces that share one hc session.
pub fn workspace_label(workspace: &Path) -> Result<String> {
    let canonical = fs::canonicalize(workspace).context("resolve workspace root")?;
    let mut hash = Sha256::new();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        hash.update(canonical.as_os_str().as_bytes());
    }
    #[cfg(not(unix))]
    hash.update(canonical.to_string_lossy().as_bytes());
    Ok(hex::encode(&hash.finalize()[..12]))
}

pub fn panel_name(workspace: &Path, room_id: &str, bot_id: &str) -> Result<String> {
    let canonical = fs::canonicalize(workspace).context("resolve workspace root")?;
    let mut hash = Sha256::new();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        hash.update(canonical.as_os_str().as_bytes());
    }
    #[cfg(not(unix))]
    hash.update(canonical.to_string_lossy().as_bytes());
    hash.update([0]);
    hash.update(room_id.as_bytes());
    hash.update([0]);
    hash.update(bot_id.as_bytes());
    Ok(format!("tr-{}", hex::encode(&hash.finalize()[..12])))
}

/// The CLI recipe an outside process runs to reach one Room: exports for the
/// non-default workspace (the given root, when `TEAROOM_HOME` marks one
/// active) and for the service directory and hc session when they are set in
/// this environment, then the read and send commands. The desktop's Copy room
/// link and `room show`'s `joinRecipe` share this one source.
pub fn join_recipe(root: &Path, number: u64, room_id: &str) -> String {
    let mut recipe = String::new();
    let quote = |v: &std::ffi::OsStr| v.to_string_lossy().replace('\'', "'\\''");
    if std::env::var_os("TEAROOM_HOME").is_some_and(|v| !v.is_empty()) {
        recipe.push_str(&format!(
            "export TEAROOM_HOME='{}'\n",
            quote(root.as_os_str())
        ));
    }
    for name in ["TEAROOM_SERVICE_DIR", "HC_SOCKET", "HC_SESSION"] {
        if let Some(v) = std::env::var_os(name).filter(|v| !v.is_empty()) {
            recipe.push_str(&format!("export {name}='{}'\n", quote(&v)));
        }
    }
    let room = format!("'#{number}'");
    recipe.push_str(&format!(
        "# Room #{number} ({room_id})\n\
         tearoom room show --room {room}\n\
         tearoom read --room {room}\n\
         tearoom bot list\n\
         tearoom send --room {room} --to @<bot> --text \"...\"\n\
         # say what you want from the Bot in the send line above"
    ));
    recipe
}
