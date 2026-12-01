//! Room collaboration runtime: Bot homes, progress projection, hc panels, and dispatch.
pub mod bot_home;
pub mod dispatch;
pub mod progress;
pub mod runtime;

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
