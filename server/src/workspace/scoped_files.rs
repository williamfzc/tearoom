//! Scoped Project and Task file uploads, previews, and local folder opens.
use super::dashboard::cached_store;
use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use tearoom::store::Store;

pub async fn project_attachment_upload(
    project: String,
    name: String,
    mime: String,
    data: String,
) -> Result<Value, String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let project = store.resolve_project(&project)?;
        let reference = tearoom::store::attachments::save(
            &store.project_files_dir(&project.id),
            &name,
            &mime,
            &data,
        )?;
        Ok(serde_json::to_value(reference)?)
    })
    .await
}

pub async fn task_attachment_upload(
    task: String,
    name: String,
    mime: String,
    data: String,
) -> Result<Value, String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let task = store.resolve_task(&task)?;
        let reference = tearoom::store::attachments::save(
            &store.task_files_dir(&task.id),
            &name,
            &mime,
            &data,
        )?;
        Ok(serde_json::to_value(reference)?)
    })
    .await
}

pub async fn project_file_preview(
    project: String,
    file: String,
    mime: Option<String>,
) -> Result<Value, String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let project = store.resolve_project(&project)?;
        preview_directory(
            &store,
            &store.project_files_dir(&project.id),
            &file,
            "Project",
            mime.as_deref(),
        )
    })
    .await
}

pub async fn project_files_open(project: String) -> Result<(), String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let project = store.resolve_project(&project)?;
        open(&scoped_dir(&store, &store.project_files_dir(&project.id))?)
    })
    .await
}

pub async fn task_files_open(task: String) -> Result<(), String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let task = store.resolve_task(&task)?;
        open(&scoped_dir(&store, &store.task_files_dir(&task.id))?)
    })
    .await
}

pub async fn task_workspace_open(task: String) -> Result<(), String> {
    blocking(move || {
        let store = cached_store(&Store::workspace_root()?)?;
        let task = store.resolve_task(&task)?;
        let dir = store.task_workspace_dir(&task);
        if task.workspace.is_none() {
            fs::create_dir_all(&dir)?;
        } else if !dir.is_dir() {
            bail!("workspace directory does not exist: {}", dir.display());
        }
        open(&dir)
    })
    .await
}

pub async fn task_file_preview(
    task: String,
    file: String,
    mime: Option<String>,
) -> Result<Value, String> {
    blocking(move || preview(&task, &file, mime.as_deref())).await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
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
        .filter_map(|entry| entry.file_name().into_string().ok())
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

fn preview(task_ref: &str, name: &str, mime: Option<&str>) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let task = store.resolve_task(task_ref)?;
    preview_directory(&store, &store.task_files_dir(&task.id), name, "Task", mime)
}

fn preview_directory(
    store: &Store,
    directory: &Path,
    name: &str,
    owner: &str,
    supplied_mime: Option<&str>,
) -> Result<Value> {
    let mut components = Path::new(name).components();
    if name.contains(['/', '\\'])
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
    {
        bail!("file must be a single name inside {owner} files/");
    }
    let root = scoped_dir(store, directory)?;
    let candidate = root.join(name);
    let meta =
        fs::symlink_metadata(&candidate).with_context(|| format!("missing {owner} file {name}"))?;
    if !meta.is_file() || candidate.canonicalize()? != candidate {
        bail!("refusing non-regular or symlinked Task file {name}");
    }

    let ext = candidate
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    let media = preview_type(&ext.to_ascii_lowercase());
    if name.starts_with("attachment-") && supplied_mime.is_some() {
        let limit = tearoom::store::attachments::MAX_ATTACHMENT_BYTES as u64;
        let (kind, mime) = match media {
            Some(("image", mime, _)) if mime != "image/svg+xml" => ("image", mime),
            _ => ("download", "application/octet-stream"),
        };
        let mut bytes = Vec::new();
        if meta.len() <= limit {
            File::open(&candidate)?
                .take(limit + 1)
                .read_to_end(&mut bytes)?;
        }
        if meta.len() > limit || bytes.len() as u64 > limit {
            bail!("attachment exceeds the size limit");
        }
        return Ok(
            json!({"kind":kind,"file":name,"mime":mime,"dataUrl":format!("data:{mime};base64,{}", STANDARD.encode(bytes))}),
        );
    }
    let Some((kind, mime, limit)) = media else {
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
