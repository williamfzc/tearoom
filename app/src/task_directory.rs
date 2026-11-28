//! Desktop task-directory commands and Git inspection: explicit user selections
//! enter the task Store through the shared binding API; Git resolves checkouts.

use crate::cli_runner::child_path;
use crate::commands::AppState;
use crate::workspace;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use tauri::State;
use tearoom::tasks;

#[tauri::command]
pub fn task_pick_directory() -> Result<Value, String> {
    let directory = serde_json::to_value(pick_directory())
        .map_err(|_| "selected directory path is not UTF-8".to_owned())?;
    Ok(json!({ "directory": directory }))
}

fn pick_directory() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Choose a task directory")
        .pick_folder()
}

#[tauri::command]
pub fn task_bind_directory(
    room: String,
    kind: String,
    directory: Option<String>,
) -> Result<Value, String> {
    bind_directory(&room, &kind, directory.as_deref()).map_err(|error| format!("{error:#}"))
}

fn bind_directory(room: &str, kind: &str, directory: Option<&str>) -> Result<Value> {
    let selected = match kind {
        "pick" => match pick_directory() {
            Some(path) => Some(path),
            None => return Ok(json!({ "directory": null })),
        },
        "existing" => Some(PathBuf::from(directory.context("choose a directory")?)),
        "managed" => None,
        _ => bail!("unknown directory choice {kind:?}"),
    };
    let store = tasks::ensure()?;
    let selected = match selected {
        Some(path) => path,
        None => tasks::managed_directory(&store, room)?,
    };
    let directory = tasks::bind(&store, room, &selected)?;
    Ok(json!({ "directory": directory }))
}

#[tauri::command]
pub async fn task_open_directory(room: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        open_directory(&room).map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn open_directory(room: &str) -> Result<()> {
    // A launch's refusal is the one rule for an unusable directory.
    let path =
        tasks::launch_binding(&tasks::ensure()?, room)?.context("task has no bound directory")?;
    let program = match std::env::consts::OS {
        "macos" => "open",
        "windows" => "explorer.exe",
        _ => "xdg-open",
    };
    let output = Command::new(program)
        .env("PATH", child_path())
        .arg(&path)
        .output()
        .context("could not open the task directory in the file manager")?;
    checked(output, "open task directory")?;
    Ok(())
}

#[derive(Serialize)]
pub struct Repository {
    primary: PathBuf,
    current: PathBuf,
    worktrees: Vec<Checkout>,
}

#[derive(Serialize)]
struct Checkout {
    path: PathBuf,
    branch: Option<String>,
}

#[tauri::command]
pub async fn task_worktrees(
    state: State<'_, Arc<AppState>>,
    directory: String,
) -> Result<Option<Repository>, String> {
    let config = state.config_path().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let result = inspect_repository(Path::new(&directory));
        if let Ok(Some(repository)) = &result {
            if let Err(error) = workspace::remember_repository(&config, &repository.primary) {
                eprintln!("tearoom-app: could not remember repository: {error:#}");
            }
        }
        result.map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn task_create_worktree(
    room: String,
    directory: String,
    branch: String,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        create_worktree(&room, Path::new(&directory), &branch)
            .map(|directory| json!({ "directory": directory }))
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn create_worktree(room: &str, directory: &Path, branch: &str) -> Result<PathBuf> {
    let repository = inspect_repository(directory)?.context("choose a Git checkout")?;
    let store = tasks::ensure()?;
    let room = store.resolve_room(room)?;
    let root = store.root().parent().context("task Store has no parent")?;
    let path = add_worktree(&repository.current, &root.join("worktrees"), &room, branch)?;
    tasks::bind(&store, &room, &path).with_context(|| {
        format!(
            "worktree created at {}; bind it as an existing directory",
            path.display()
        )
    })
}

fn inspect_repository(directory: &Path) -> Result<Option<Repository>> {
    if !directory.is_absolute() || !directory.is_dir() {
        bail!("selected directory is unavailable: {}", directory.display());
    }
    let output = match git(directory, &["rev-parse", "--show-toplevel"]) {
        Ok(output) => output,
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            return Ok(None)
        }
        Err(error) => return Err(error),
    };
    if !output.status.success() && git_detail(&output).contains("not a git repository") {
        return Ok(None);
    }
    let top = checked(output, "read Git checkout")?;
    let top = String::from_utf8(top).context("Git checkout path is not UTF-8")?;
    let current = PathBuf::from(top.strip_suffix('\n').unwrap_or(&top));
    let output = git(&current, &["worktree", "list", "--porcelain", "-z"])?;
    let data = checked(output, "list Git worktrees")?;
    let data = String::from_utf8(data).context("Git worktree paths are not UTF-8")?;
    let worktrees: Vec<Checkout> = data
        .split("\0\0")
        .filter_map(|entry| {
            let mut fields = entry.split('\0');
            let path = PathBuf::from(fields.next()?.strip_prefix("worktree ")?);
            let branch = fields.find_map(|field| field.strip_prefix("branch refs/heads/"));
            Some(Checkout {
                path,
                branch: branch.map(str::to_owned),
            })
        })
        .collect();
    let primary = worktrees
        .first()
        .context("Git reported no checkouts")?
        .path
        .clone();
    Ok(Some(Repository {
        primary,
        current,
        worktrees,
    }))
}

/// What a bound task directory is, as `(kind, branch)`: "managed" at the
/// managed location, "worktree" when its `.git` entry is a file, "checkout"
/// when that entry is a directory, else "folder". The kind never runs Git;
/// only a repository asks for its branch, so a missing Git costs the branch
/// and never the kind. Paths compare resolved, literally when they do not.
pub fn classify(directory: &Path, managed: Option<&Path>) -> (&'static str, Option<String>) {
    let kind = match fs::symlink_metadata(directory.join(".git")) {
        Ok(entry) if entry.file_type().is_dir() => "checkout",
        Ok(entry) if entry.file_type().is_file() => "worktree",
        _ => "folder",
    };
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let managed = managed.is_some_and(|path| resolved(path) == resolved(directory));
    let branch = (kind != "folder").then(|| branch_at(directory)).flatten();
    (if managed { "managed" } else { kind }, branch)
}

fn add_worktree(checkout: &Path, base: &Path, room: &str, branch: &str) -> Result<PathBuf> {
    let branch = branch.trim();
    if branch.is_empty()
        || branch.starts_with('-')
        || !git(
            checkout,
            &["check-ref-format", &format!("refs/heads/{branch}")],
        )?
        .status
        .success()
    {
        bail!("invalid Git branch name {branch:?}");
    }
    fs::create_dir_all(base)?;
    if fs::symlink_metadata(base)?.file_type().is_symlink() {
        bail!(
            "task worktrees directory is a symbolic link: {}",
            base.display()
        );
    }
    let path = (1..=1000)
        .find_map(|number| {
            let name = if number == 1 {
                room.to_owned()
            } else {
                format!("{room}-{number}")
            };
            let path = base.join(name);
            match fs::create_dir(&path) {
                Ok(()) => Some(Ok(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        })
        .context("could not choose a worktree path")??;
    let result = path
        .to_str()
        .context("worktree path is not UTF-8")
        .and_then(|target| {
            git(
                checkout,
                &["worktree", "add", "--quiet", "-b", branch, "--", target],
            )
        })
        .and_then(|output| checked(output, "create Git worktree"));
    if let Err(error) = result {
        // A failed hook can leave a real checkout. Removing only an empty
        // reservation preserves any Git metadata and user files.
        let _ = fs::remove_dir(&path);
        return Err(error).with_context(|| format!("worktree target was {}", path.display()));
    }
    Ok(path)
}

fn git(directory: &Path, args: &[&str]) -> Result<Output> {
    Command::new("git")
        .env("PATH", child_path())
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .arg("-C")
        .arg(directory)
        .args(args)
        .output()
        .context("cannot run Git")
}

/// The branch checked out at `directory`, or `None` when Git is missing, fails,
/// or reports a detached HEAD.
pub(crate) fn branch_at(directory: &Path) -> Option<String> {
    let output = git(directory, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_detail(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

fn checked(output: Output, operation: &str) -> Result<Vec<u8>> {
    if !output.status.success() {
        bail!("{operation}: {}", git_detail(&output));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_primary_checkout_from_linked_worktree_with_spaces() {
        let temporary = tempfile::tempdir().unwrap();
        let base = temporary.path().canonicalize().unwrap();
        assert!(inspect_repository(&base).unwrap().is_none());
        let primary = base.join("primary checkout");
        fs::create_dir(&primary).unwrap();
        checked(
            git(&primary, &["init", "-q", "-b", "main"]).unwrap(),
            "init Git",
        )
        .unwrap();
        checked(
            git(
                &primary,
                &[
                    "-c",
                    "user.name=Tearoom Test",
                    "-c",
                    "user.email=tearoom@example.test",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "--quiet",
                    "--allow-empty",
                    "-m",
                    "Initial",
                ],
            )
            .unwrap(),
            "create fixture commit",
        )
        .unwrap();
        let managed = base.join("managed worktrees");
        let linked = add_worktree(&primary, &managed, "task", "codex/task").unwrap();
        let repository = inspect_repository(&linked).unwrap().unwrap();
        assert_eq!(repository.primary, primary);
        assert_eq!(repository.current, linked);
        assert_eq!(repository.worktrees.len(), 2);
        assert_eq!(
            repository.worktrees[1].branch.as_deref(),
            Some("codex/task")
        );
        assert!(add_worktree(&primary, &managed, "other-task", "--invalid").is_err());
        assert!(!managed.join("other-task").exists());
    }
}
