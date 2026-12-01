//! Desktop IPC for Room reads, Room CLI mutations, Record sends, and files/ folder opening.
#[path = "room_detail.rs"]
mod detail;

use crate::cli_runner::{parse_bot_values, run_checked};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::process::Command;
use tearoom::store::Store;

#[tauri::command]
pub async fn room_create(
    title: String,
    parent: Option<String>,
    bots: Vec<String>,
    coordinator: Option<String>,
    note: Option<String>,
    assign_text: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        room_create_impl(
            &title,
            parent.as_deref(),
            &bots,
            coordinator.as_deref(),
            note.as_deref(),
            assign_text.as_deref(),
            idempotency_key.as_deref(),
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room create task failed: {e}"))?
}

#[tauri::command]
pub async fn room_update(room: String, title: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_checked(&["room", "update", "--room", &room, "--title", &title])
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room update task failed: {e}"))?
}

#[tauri::command]
pub async fn room_delete(room: String, confirm: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec!["room", "delete", "--room", &room];
        if confirm {
            args.push("--confirm");
        }
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room delete task failed: {e}"))?
}

#[tauri::command]
pub async fn room_bots_update(
    room: String,
    add: Vec<String>,
    remove: Vec<String>,
    coordinator: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        room_bots_impl(&room, &add, &remove, coordinator.as_deref()).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room bots task failed: {e}"))?
}

#[tauri::command]
pub fn room_detail(room: String) -> Result<Value, String> {
    detail::room_detail_impl(&room).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn room_records(room: String, after: u64) -> Result<Value, String> {
    let store = Store::open_default().map_err(|e| format!("{e:#}"))?;
    let records = store
        .read(&room, after, None)
        .map_err(|e| format!("{e:#}"))?;
    Ok(json!({ "records": records }))
}

#[tauri::command]
pub async fn send_message(
    room: String,
    text: String,
    to: Vec<String>,
    author: Option<String>,
    reply_to: Option<String>,
    progress: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        send_impl(
            &room,
            &text,
            &to,
            author.as_deref(),
            reply_to.as_deref(),
            progress.as_deref(),
            idempotency_key.as_deref(),
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("send task failed: {e}"))?
}

#[tauri::command]
pub fn room_files_open(room: String) -> Result<(), String> {
    let store = Store::open_default().map_err(|e| format!("{e:#}"))?;
    let r = store.resolve_room(&room).map_err(|e| format!("{e:#}"))?;
    let dir = store
        .ensure_room_files_dir(&r.id)
        .map_err(|e| format!("{e:#}"))?;
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(&dir).status();
    #[cfg(not(target_os = "macos"))]
    let status = Command::new("xdg-open").arg(&dir).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("open files folder failed with status {s}")),
        Err(e) => Err(format!("cannot open files folder: {e}")),
    }
}

fn room_create_impl(
    title: &str,
    parent: Option<&str>,
    bots: &[String],
    coordinator: Option<&str>,
    note: Option<&str>,
    assign_text: Option<&str>,
    idempotency_key: Option<&str>,
) -> Result<Value> {
    let parsed_bots = parse_bot_values(bots)?;
    if parsed_bots.is_empty() {
        bail!("choose at least one Bot via @");
    }
    let bot_csv = parsed_bots.join(",");
    let mut args = vec![
        "room".to_owned(),
        "init".to_owned(),
        "--title".to_owned(),
        title.to_owned(),
        "--bot".to_owned(),
        bot_csv.clone(),
    ];
    if let Some(p) = parent.filter(|s| !s.trim().is_empty()) {
        args.push("--parent".into());
        args.push(p.to_owned());
    }
    if let Some(c) = coordinator.filter(|s| !s.trim().is_empty()) {
        args.push("--coordinator".into());
        args.push(c.to_owned());
    }
    if let Some(n) = note.filter(|s| !s.trim().is_empty()) {
        if assign_text.is_none_or(|a| a.trim().is_empty()) {
            args.push("--note".into());
            args.push(n.to_owned());
        }
    }
    let created = run_checked(&args)?;
    if let Some(text) = assign_text.map(str::trim).filter(|s| !s.is_empty()) {
        let id = created["id"].as_str().unwrap_or(title);
        let to_csv = parsed_bots
            .iter()
            .map(|b| format!("@{b}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut send_args = vec![
            "send".to_owned(),
            "--room".to_owned(),
            id.to_owned(),
            "--to".to_owned(),
            to_csv,
            "--text".to_owned(),
            text.to_owned(),
        ];
        if let Some(key) = idempotency_key.filter(|k| !k.trim().is_empty()) {
            send_args.push("--idempotency-key".into());
            send_args.push(key.to_owned());
        }
        run_checked(&send_args)?;
    }
    Ok(created)
}

fn room_bots_impl(
    room: &str,
    add: &[String],
    remove: &[String],
    coordinator: Option<&str>,
) -> Result<Value> {
    let mut args = vec![
        "room".to_owned(),
        "bots".to_owned(),
        "--room".to_owned(),
        room.to_owned(),
    ];
    let add = parse_bot_values(add)?;
    let remove = parse_bot_values(remove)?;
    if !add.is_empty() {
        args.push("--add".into());
        args.push(add.join(","));
    }
    if !remove.is_empty() {
        args.push("--remove".into());
        args.push(remove.join(","));
    }
    if let Some(coord) = coordinator {
        args.push("--coordinator".into());
        args.push(coord.to_owned());
    }
    run_checked(&args)
}

fn send_impl(
    room: &str,
    text: &str,
    to: &[String],
    author: Option<&str>,
    reply_to: Option<&str>,
    progress: Option<&str>,
    idempotency_key: Option<&str>,
) -> Result<Value> {
    let mut args = vec![
        "send".to_owned(),
        "--room".to_owned(),
        room.to_owned(),
        "--text".to_owned(),
        text.to_owned(),
    ];
    if let Some(a) = author.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--as".into());
        args.push(a.to_owned());
    }
    let parsed_to = parse_bot_values(to)?;
    if !parsed_to.is_empty() {
        args.push("--to".into());
        args.push(
            parsed_to
                .iter()
                .map(|b| format!("@{b}"))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    if let Some(r) = reply_to.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--reply-to".into());
        args.push(r.to_owned());
    }
    if let Some(p) = progress.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--progress".into());
        args.push(p.to_owned());
    }
    if let Some(k) = idempotency_key.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("--idempotency-key".into());
        args.push(k.to_owned());
    }
    run_checked(&args)
}
