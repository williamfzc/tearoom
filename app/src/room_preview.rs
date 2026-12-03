//! Safe `rooms/<id>/files/` folder opening and inline media/HTML preview loading.
use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use tearoom::store::Store;

const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_HTML_BYTES: u64 = 512 * 1024;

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

#[tauri::command]
pub fn room_file_preview(room: String, file: String) -> Result<Value, String> {
    preview_impl(&room, &file).map_err(|e| format!("{e:#}"))
}

fn preview_impl(room_ref: &str, file: &str) -> Result<Value> {
    let name = single_file_name(file)?;
    let store = Store::open_default()?;
    let room = store.resolve_room(room_ref)?;
    let files_dir = store.room_files_dir(&room.id);
    if !files_dir.is_dir() {
        bail!("missing room file {name}");
    }
    let canon_dir = files_dir
        .canonicalize()
        .context("cannot resolve room files directory")?;
    let candidate = files_dir.join(name);
    let meta =
        fs::symlink_metadata(&candidate).with_context(|| format!("missing room file {name}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        bail!("refusing non-regular or symlinked file {name}");
    }
    let canon_file = candidate
        .canonicalize()
        .with_context(|| format!("cannot resolve room file {name}"))?;
    if !canon_file.starts_with(&canon_dir) {
        bail!("path escapes room files directory: {name}");
    }

    let size = meta.len();
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if let Some(mime) = image_mime(&ext) {
        if size > MAX_IMAGE_BYTES {
            return Ok(json!({
                "kind": "unsupported",
                "file": name,
                "size": size,
                "reason": "image exceeds 4 MiB preview limit",
            }));
        }
        let bytes = fs::read(&canon_file)?;
        return Ok(json!({
            "kind": "image",
            "file": name,
            "mime": mime,
            "dataUrl": format!("data:{mime};base64,{}", STANDARD.encode(bytes)),
        }));
    }

    if matches!(ext.as_str(), "html" | "htm") {
        if size > MAX_HTML_BYTES {
            return Ok(json!({
                "kind": "unsupported",
                "file": name,
                "size": size,
                "reason": "HTML file exceeds 512 KiB preview limit",
            }));
        }
        let html = fs::read_to_string(&canon_file).context("HTML file must be valid UTF-8")?;
        return Ok(json!({
            "kind": "html",
            "file": name,
            "html": html,
        }));
    }

    Ok(json!({
        "kind": "unsupported",
        "file": name,
        "size": size,
    }))
}

fn single_file_name(file: &str) -> Result<&str> {
    let trimmed = file.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains('/') {
        bail!("file must be a single name inside files/");
    }
    let mut comps = PathBuf::from(trimmed);
    let mut parts = comps.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => {
            let _ = &mut comps;
            Ok(trimmed)
        }
        _ => bail!("invalid file name: {file}"),
    }
}

fn image_mime(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}
