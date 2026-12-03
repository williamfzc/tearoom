//! Desktop IPC for Room reads, Room CLI mutations, and Record sends.
#[path = "room_detail.rs"]
mod detail;
pub(crate) use detail::cached_store;

use crate::cli_runner::{parse_bot_values, parse_send_values, run_checked};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use tearoom::core::derive_starter_title;
use tearoom::store::Store;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn room_create(
    title: Option<String>,
    parent: Option<String>,
    bots: Vec<String>,
    coordinator: Option<String>,
    tags: Option<Vec<String>>,
    note: Option<String>,
    assign_text: Option<String>,
    idempotency_key: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        room_create_impl(RoomCreateArgs {
            title: title.as_deref(),
            parent: parent.as_deref(),
            bots: &bots,
            coordinator: coordinator.as_deref(),
            tags: &tags.unwrap_or_default(),
            note: note.as_deref(),
            assign_text: assign_text.as_deref(),
            idempotency_key: idempotency_key.as_deref(),
        })
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room create task failed: {e}"))?
}

#[tauri::command]
pub async fn room_update(
    room: String,
    title: Option<String>,
    add_bots: Option<Vec<String>>,
    remove_bots: Option<Vec<String>>,
    coordinator: Option<String>,
    add_tags: Option<Vec<String>>,
    remove_tags: Option<Vec<String>>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        room_update_impl(
            &room,
            title.as_deref(),
            &add_bots.unwrap_or_default(),
            &remove_bots.unwrap_or_default(),
            coordinator.as_deref(),
            &add_tags.unwrap_or_default(),
            &remove_tags.unwrap_or_default(),
        )
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room update task failed: {e}"))?
}

#[tauri::command]
pub async fn room_restart(
    room: String,
    bot: String,
    confirm: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut args = vec![
            "room".into(),
            "restart".into(),
            "--room".into(),
            room,
            "--bot".into(),
            bot,
        ];
        if confirm.unwrap_or(false) {
            args.push("--confirm".into());
        }
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room restart task failed: {e}"))?
}

#[tauri::command]
pub async fn room_delete(room: String, confirm: bool) -> Result<Value, String> {
    if !confirm {
        return Err("confirmation is required to delete a Room".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        run_checked(&["room", "delete", "--room", &room, "--confirm"]).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("room delete task failed: {e}"))?
}

#[tauri::command]
pub fn room_detail(room: String) -> Result<Value, String> {
    detail::room_detail_impl(&room).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn room_records(room: String, after: u64) -> Result<Value, String> {
    let root = Store::workspace_root().map_err(|e| format!("{e:#}"))?;
    let store = cached_store(&root).map_err(|e| format!("{e:#}"))?;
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

struct RoomCreateArgs<'a> {
    title: Option<&'a str>,
    parent: Option<&'a str>,
    bots: &'a [String],
    coordinator: Option<&'a str>,
    tags: &'a [String],
    note: Option<&'a str>,
    assign_text: Option<&'a str>,
    idempotency_key: Option<&'a str>,
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn room_create_impl(input: RoomCreateArgs<'_>) -> Result<Value> {
    let parsed_bots = parse_bot_values(input.bots)?;
    if parsed_bots.is_empty() {
        bail!("choose at least one Bot via @");
    }
    let clean_assign = non_empty(input.assign_text);
    let clean_note = non_empty(input.note);
    let explicit_title = non_empty(input.title);
    let derived_title = if explicit_title.is_none() && clean_note.is_none() {
        clean_assign.and_then(derive_starter_title)
    } else {
        None
    };
    let mut args = vec![
        "room".into(),
        "create".into(),
        "--bot".into(),
        parsed_bots.join(","),
    ];
    push_opt(
        &mut args,
        "--title",
        explicit_title.or(derived_title.as_deref()),
    );
    push_opt(&mut args, "--parent", non_empty(input.parent));
    push_opt(&mut args, "--coordinator", non_empty(input.coordinator));
    push_tags(&mut args, "--tag", input.tags);
    push_opt(
        &mut args,
        "--note",
        clean_note.filter(|_| clean_assign.is_none()),
    );
    let created = run_checked(&args)?;
    if let Some(text) = clean_assign {
        let id = created["id"].as_str().unwrap_or("room");
        let to_csv = parsed_bots
            .iter()
            .map(|b| format!("@{b}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut send_args = vec![
            "send".into(),
            "--room".into(),
            id.into(),
            "--to".into(),
            to_csv,
            "--text".into(),
            text.into(),
        ];
        push_opt(
            &mut send_args,
            "--idempotency-key",
            non_empty(input.idempotency_key),
        );
        run_checked(&send_args)?;
    }
    Ok(created)
}

fn room_update_impl(
    room: &str,
    title: Option<&str>,
    add_bots: &[String],
    remove_bots: &[String],
    coordinator: Option<&str>,
    add_tags: &[String],
    remove_tags: &[String],
) -> Result<Value> {
    let mut args = vec!["room".into(), "update".into(), "--room".into(), room.into()];
    push_opt(
        &mut args,
        "--title",
        title.map(str::trim).filter(|s| !s.is_empty()),
    );
    let add = parse_bot_values(add_bots)?;
    let remove = parse_bot_values(remove_bots)?;
    if !add.is_empty() {
        args.extend(["--add-bot".into(), add.join(",")]);
    }
    if !remove.is_empty() {
        args.extend(["--remove-bot".into(), remove.join(",")]);
    }
    push_opt(&mut args, "--coordinator", coordinator);
    push_tags(&mut args, "--add-tag", add_tags);
    push_tags(&mut args, "--remove-tag", remove_tags);
    run_checked(&args)
}

fn push_opt(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(v) = value {
        args.push(flag.into());
        args.push(v.into());
    }
}

fn push_tags(args: &mut Vec<String>, flag: &str, tags: &[String]) {
    for tag in tags.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        args.push(flag.into());
        args.push(tag.into());
    }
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
        "send".into(),
        "--room".into(),
        room.into(),
        "--text".into(),
        text.into(),
    ];
    push_opt(&mut args, "--as", non_empty(author));
    let parsed_to = parse_send_values(to)?;
    if !parsed_to.is_empty() {
        let csv = parsed_to
            .iter()
            .map(|b| format!("@{b}"))
            .collect::<Vec<_>>()
            .join(",");
        args.extend(["--to".into(), csv]);
    }
    push_opt(&mut args, "--reply-to", non_empty(reply_to));
    push_opt(&mut args, "--progress", non_empty(progress));
    push_opt(&mut args, "--idempotency-key", non_empty(idempotency_key));
    run_checked(&args)
}
