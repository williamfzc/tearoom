//! Opens Project and Task folders and reads bounded inline Task previews.

use crate::dashboard::cached_store;
use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use tearoom::store::Store;

#[tauri::command]
pub async fn project_files_open(project: String) -> Result<(), String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let project = store.resolve_project(&project)?;
        open(&scoped_dir(&store, &store.project_files_dir(&project.id))?)
    })
    .await
}

#[tauri::command]
pub async fn task_files_open(task: String) -> Result<(), String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let task = store.resolve_task(&task)?;
        open(&scoped_dir(&store, &store.task_files_dir(&task.id))?)
    })
    .await
}

#[tauri::command]
pub async fn task_file_preview(task: String, file: String) -> Result<Value, String> {
    blocking(move || preview(&task, &file)).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

pub(crate) fn scoped_dir(store: &Store, directory: &Path) -> Result<PathBuf> {
    let relative = directory.strip_prefix(store.root())?;
    let expected = store.root().canonicalize()?.join(relative);
    let resolved = directory
        .canonicalize()
        .with_context(|| format!("cannot resolve files folder {}", directory.display()))?;
    if resolved != expected || !resolved.is_dir() {
        bail!("refusing a redirected files folder {}", directory.display());
    }
    Ok(resolved)
}

/// Return every safe regular file in a Task's files directory.
///
/// Preview support is decided by the UI/preview command; enumeration must not
/// hide a valid non-preview deliverable or follow a symlink out of the folder.
pub(crate) fn task_preview_files(store: &Store, task: &str) -> Vec<String> {
    let Ok(dir) = scoped_dir(store, &store.task_files_dir(task)) else {
        return Vec::new();
    };
    let Ok(entries) = dir.read_dir() else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(name)
        })
        .collect();
    files.sort();
    files
}

fn open(directory: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(target_os = "macos"))]
    let opener = "xdg-open";
    let status = Command::new(opener)
        .arg(directory)
        .status()
        .context("cannot open files folder")?;
    if !status.success() {
        bail!("open files folder failed with status {status}");
    }
    Ok(())
}

fn preview(task_ref: &str, name: &str) -> Result<Value> {
    let mut components = Path::new(name).components();
    if name.contains(['/', '\\'])
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
    {
        bail!("file must be a single name inside files/");
    }
    let store = cached_store(&Store::workspace_root()?)?;
    let task = store.resolve_task(task_ref)?;
    let root = scoped_dir(&store, &store.task_files_dir(&task.id))?;
    let candidate = root.join(name);
    let meta =
        fs::symlink_metadata(&candidate).with_context(|| format!("missing Task file {name}"))?;
    if !meta.is_file() || candidate.canonicalize()? != candidate {
        bail!("refusing non-regular or symlinked Task file {name}");
    }

    let ext = candidate
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    let Some((kind, mime, limit)) = preview_type(&ext.to_ascii_lowercase()) else {
        return Ok(json!({"kind":"unsupported","file":name,"size":meta.len()}));
    };
    let mut bytes = Vec::new();
    if meta.len() <= limit {
        File::open(&candidate)?
            .take(limit + 1)
            .read_to_end(&mut bytes)?;
    }
    if meta.len() > limit || bytes.len() as u64 > limit {
        return Ok(json!({
            "kind":"unsupported","file":name,"size":meta.len().max(bytes.len() as u64),
            "reason":format!("{kind} exceeds {} KiB preview limit", limit / 1024)
        }));
    }
    if kind == "html" {
        let html = String::from_utf8(bytes).context("HTML file must be valid UTF-8")?;
        return Ok(json!({"kind":"html","file":name,"html":html}));
    }
    if kind == "text" {
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(json!({
                "kind":"unsupported","file":name,"size":meta.len(),
                "reason":"File is not valid UTF-8"
            }));
        };
        return Ok(json!({"kind":"text","file":name,"text":text}));
    }
    Ok(json!({
        "kind":kind,"file":name,"mime":mime,
        "dataUrl":format!("data:{mime};base64,{}", STANDARD.encode(bytes))
    }))
}

fn preview_type(ext: &str) -> Option<(&'static str, &'static str, u64)> {
    let mime = match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "html" | "htm" => return Some(("html", "text/html", 512 * 1024)),
        "md" | "markdown" | "txt" | "log" | "json" => {
            return Some(("text", "text/plain", 256 * 1024))
        }
        "mp4" => return Some(("video", "video/mp4", 12 * 1024 * 1024)),
        "webm" => return Some(("video", "video/webm", 12 * 1024 * 1024)),
        _ => return None,
    };
    Some(("image", mime, 4 * 1024 * 1024))
}
