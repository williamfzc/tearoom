//! Workspace Bot CRUD (via CLI) and scoped Bot-home file access.
use super::cli_runner::run_checked;
use super::dashboard::cached_store;
use super::scoped_files::scoped_dir;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use tearoom::store::Store;

pub async fn bot_create(
    name: String,
    command: Vec<String>,
    soul: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        bot_create_impl(&name, &command, soul.as_deref()).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("bot create task failed: {e}"))?
}

pub async fn bot_update(
    bot: String,
    name: Option<String>,
    command: Option<Vec<String>>,
    soul: Option<String>,
) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        bot_update_impl(&bot, name.as_deref(), command.as_deref(), soul.as_deref())
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("bot update task failed: {e}"))?
}

/// The CLI enforces confirmation and Project membership before removing a Bot.
pub async fn bot_delete(bot: String, confirm: Option<bool>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let mut args = vec![
            "bot".to_owned(),
            "delete".to_owned(),
            "--bot".to_owned(),
            bot,
        ];
        if confirm.unwrap_or(false) {
            args.push("--confirm".into());
        }
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("bot delete task failed: {e}"))?
}

pub async fn bot_thread_create(bot: String, title: Option<String>) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let mut args = vec![
            "bot".to_owned(),
            "thread".to_owned(),
            "create".to_owned(),
            "--bot".to_owned(),
            bot,
        ];
        if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
            args.push("--title".into());
            args.push(title);
        }
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("bot thread create failed: {e}"))?
}

pub async fn bot_thread_close(project: String, confirm: bool) -> Result<Value, String> {
    if !confirm {
        return Err("confirmation is required to close a side session".into());
    }
    tokio::task::spawn_blocking(move || {
        let args = vec![
            "bot".to_owned(),
            "thread".to_owned(),
            "close".to_owned(),
            "--project".to_owned(),
            project,
            "--confirm".to_owned(),
        ];
        run_checked(&args).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| format!("bot thread close failed: {e}"))?
}

pub fn bot_files_list(bot: String) -> Result<Value, String> {
    bot_files_list_impl(&bot).map_err(|e| format!("{e:#}"))
}

pub fn bot_file_read(bot: String, path: String) -> Result<Value, String> {
    bot_file_read_impl(&bot, &path).map_err(|e| format!("{e:#}"))
}

pub fn bot_file_write(bot: String, path: String, content: String) -> Result<Value, String> {
    bot_file_write_impl(&bot, &path, &content).map_err(|e| format!("{e:#}"))
}

fn bot_create_impl(name: &str, command: &[String], soul: Option<&str>) -> Result<Value> {
    let Some((prog, rest)) = command.split_first() else {
        bail!("--command is required");
    };
    let mut args = vec![
        "bot".to_owned(),
        "create".to_owned(),
        "--name".to_owned(),
        name.to_owned(),
        "--command".to_owned(),
        prog.to_owned(),
    ];
    for arg in rest {
        args.push("--arg".to_owned());
        args.push(arg.to_owned());
    }
    if let Some(text) = soul {
        args.push("--soul".to_owned());
        args.push(text.to_owned());
    }
    run_checked(&args)
}

fn bot_update_impl(
    bot: &str,
    name: Option<&str>,
    command: Option<&[String]>,
    soul: Option<&str>,
) -> Result<Value> {
    let mut args = vec![
        "bot".to_owned(),
        "update".to_owned(),
        "--bot".to_owned(),
        bot.to_owned(),
    ];
    if let Some(n) = name {
        args.push("--name".to_owned());
        args.push(n.to_owned());
    }
    if let Some(cmd) = command {
        let Some((prog, rest)) = cmd.split_first() else {
            bail!("--command cannot be empty");
        };
        args.push("--command".to_owned());
        args.push(prog.to_owned());
        for a in rest {
            args.push("--arg".to_owned());
            args.push(a.to_owned());
        }
    }
    if let Some(s) = soul {
        args.push("--soul".to_owned());
        args.push(s.to_owned());
    }
    run_checked(&args)
}

fn bot_files_list_impl(bot_ref: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let bot = store.resolve_bot(bot_ref)?;
    let home = store.bot_home_dir(&bot.id);
    let canon_home = scoped_dir(&store, &home)?;
    let mut files = Vec::new();
    for (name, readonly) in [
        ("SOUL.md", false),
        ("MEMORY.md", false),
        ("AGENTS.md", true),
        ("CLAUDE.md", true),
    ] {
        if regular_target(&canon_home, &home.join(name), false).is_ok() {
            files.push(json!({ "path": name, "readonly": readonly }));
        }
    }
    let mem_dir = home.join("memory");
    if let Ok(mem_dir) = scoped_dir(&store, &mem_dir) {
        let mut notes: Vec<String> = fs::read_dir(&mem_dir)?
            .flatten()
            .filter_map(|entry| {
                let p = entry.path();
                if regular_target(&canon_home, &p, false).is_ok()
                    && p.extension().and_then(|e| e.to_str()) == Some("md")
                {
                    Some(format!("memory/{}", entry.file_name().to_string_lossy()))
                } else {
                    None
                }
            })
            .collect();
        notes.sort();
        for note in notes {
            files.push(json!({ "path": note, "readonly": false }));
        }
    }
    Ok(json!({ "botId": bot.id, "home": home.display().to_string(), "files": files }))
}

fn bot_file_read_impl(bot_ref: &str, rel: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let bot = store.resolve_bot(bot_ref)?;
    let home = store.bot_home_dir(&bot.id);
    let (target, readonly) = resolve_bot_file(&home, rel)?;
    let canon_home = scoped_dir(&store, &home)?;
    regular_target(&canon_home, &target, false)?;
    let content =
        fs::read_to_string(&target).with_context(|| format!("read {}", target.display()))?;
    Ok(json!({ "path": rel, "readonly": readonly, "content": content }))
}

fn bot_file_write_impl(bot_ref: &str, rel: &str, content: &str) -> Result<Value> {
    let store = cached_store(&Store::workspace_root()?)?;
    let bot = store.resolve_bot(bot_ref)?;
    let home = store.bot_home_dir(&bot.id);
    let (target, readonly) = resolve_bot_file(&home, rel)?;
    let canon_home = scoped_dir(&store, &home)?;
    if readonly {
        bail!("generated instruction files are read-only; edit SOUL.md instead");
    }
    if target
        .parent()
        .is_some_and(|parent| parent == home.join("memory"))
        && !home.join("memory").exists()
    {
        fs::create_dir(home.join("memory"))?;
    }
    regular_target(&canon_home, &target, true)?;
    fs::write(&target, content)?;
    Ok(json!({ "path": rel, "saved": true }))
}

fn regular_target(canon_home: &Path, target: &Path, write: bool) -> Result<()> {
    let expected_parent = if target.parent().and_then(Path::file_name) == Some("memory".as_ref()) {
        canon_home.join("memory")
    } else {
        canon_home.to_owned()
    };
    let parent = target.parent().context("Bot file has no parent")?;
    if parent.canonicalize()? != expected_parent {
        bail!("path escapes Bot home directory");
    }
    match fs::symlink_metadata(target) {
        Ok(meta) if !meta.is_file() => bail!(
            "refusing non-regular or symlinked Bot file {}",
            target.display()
        ),
        Err(error) if !write || error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("cannot access {}", target.display()))
        }
        _ => {}
    }
    Ok(())
}

fn resolve_bot_file(home: &Path, rel: &str) -> Result<(PathBuf, bool)> {
    if rel.contains(['\\', '\0']) || rel.starts_with('/') || rel.contains("..") {
        bail!("invalid Bot file path {rel:?}");
    }
    match rel {
        "SOUL.md" | "MEMORY.md" => Ok((home.join(rel), false)),
        "AGENTS.md" | "CLAUDE.md" => Ok((home.join(rel), true)),
        _ => {
            let Some(name) = rel.strip_prefix("memory/") else {
                bail!(
                    "only SOUL.md, MEMORY.md, AGENTS.md, CLAUDE.md, or memory/*.md may be accessed"
                );
            };
            if name.is_empty() || name.contains('/') || !name.ends_with(".md") {
                bail!("invalid memory note path {rel:?}");
            }
            Ok((home.join("memory").join(name), false))
        }
    }
}
