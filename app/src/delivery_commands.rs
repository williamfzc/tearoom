//! Desktop IPC for adjudicating one uncertain delivery through `service resolve`.
//!
//! Adjudication settles one delivery to one Bot. It never changes the task's
//! progress and is separate from replacing a Bot panel (`room_restart`).
use crate::cli_runner::run_checked;
use anyhow::Result;
use serde_json::Value;

#[tauri::command]
pub async fn delivery_resolve(
    room: String,
    seq: u64,
    bot: String,
    outcome: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec![
            "service".to_owned(),
            "resolve".to_owned(),
            "--room".to_owned(),
            room,
            "--seq".to_owned(),
            seq.to_string(),
            "--bot".to_owned(),
            bot,
            "--outcome".to_owned(),
            outcome,
        ];
        // Only `retry` takes --confirm: it sends the same Record to the Bot again.
        if confirm.unwrap_or(false) {
            args.push("--confirm".into());
        }
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("delivery resolve task failed: {e}"))?
}
