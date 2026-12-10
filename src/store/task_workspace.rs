//! Task workspace resolution and fast, subprocess-free Git branch lookup.
//! A Task either names an explicit workspace directory or falls back to its
//! own `<TEAROOM_HOME>/tasks/<id>` directory.
use super::Store;
use crate::core::Task;
use anyhow::{bail, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Normalize a user-supplied workspace path. Empty input clears the override
/// so the Task falls back to its automatic `tasks/<id>` directory.
pub(crate) fn normalize_workspace(raw: &str) -> Result<Option<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().any(|c| c.is_control()) {
        bail!("workspace path cannot contain control characters");
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
            return Ok(Some(PathBuf::from(home).join(rest).display().to_string()));
        }
    }
    Ok(Some(trimmed.to_owned()))
}

impl Store {
    /// The automatic directory owned by a Task (`<TEAROOM_HOME>/tasks/<id>`).
    pub fn task_dir(&self, id: &str) -> PathBuf {
        self.root.join("tasks").join(id)
    }

    /// The effective workspace directory for a Task: its configured workspace
    /// path when set, otherwise its automatic `tasks/<id>` directory.
    pub fn task_workspace_dir(&self, task: &Task) -> PathBuf {
        task.workspace
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.task_dir(&task.id))
    }
}

/// Read the checked-out Git branch (or short detached SHA) for `path` without
/// spawning `git`. Supports both normal `.git` directories and worktree `.git`
/// pointer files (`gitdir: ...`).
pub fn git_branch(path: &Path) -> Option<String> {
    let mut current = if path.is_file() { path.parent()? } else { path };
    for _ in 0..64 {
        let dot_git = current.join(".git");
        if dot_git.is_dir() {
            return read_head_branch(&dot_git.join("HEAD"));
        }
        if dot_git.is_file() {
            let text = fs::read_to_string(&dot_git).ok()?;
            let raw = text.lines().next()?.trim().strip_prefix("gitdir:")?.trim();
            let dir = Path::new(raw);
            let resolved = if dir.is_absolute() {
                dir.to_path_buf()
            } else {
                current.join(dir)
            };
            return read_head_branch(&resolved.join("HEAD"));
        }
        current = current.parent()?;
    }
    None
}

fn read_head_branch(head: &Path) -> Option<String> {
    let raw = fs::read_to_string(head).ok()?;
    let line = raw.lines().next()?.trim();
    if let Some(branch) = line.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    if let Some(rest) = line.strip_prefix("ref: ") {
        return (!rest.is_empty()).then(|| rest.to_owned());
    }
    if line.len() >= 7 && line.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("@{}", &line[..7]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_workspace_handles_empty_and_trimmed_paths() {
        assert_eq!(normalize_workspace("   ").unwrap(), None);
        assert_eq!(
            normalize_workspace("  /tmp/repo  ").unwrap().as_deref(),
            Some("/tmp/repo")
        );
        assert!(normalize_workspace("/tmp/bad\npath").is_err());
    }

    #[test]
    fn git_branch_reads_standard_repo_and_worktree_gitdir() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".git/worktrees/wt1")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let sub = repo.join("src/nested");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(git_branch(&repo).as_deref(), Some("main"));
        assert_eq!(git_branch(&sub).as_deref(), Some("main"));

        let wt = dir.path().join("wt1");
        fs::create_dir_all(&wt).unwrap();
        fs::write(
            wt.join(".git"),
            format!("gitdir: {}\n", repo.join(".git/worktrees/wt1").display()),
        )
        .unwrap();
        fs::write(
            repo.join(".git/worktrees/wt1/HEAD"),
            "ref: refs/heads/feat/task-workspace\n",
        )
        .unwrap();
        assert_eq!(git_branch(&wt).as_deref(), Some("feat/task-workspace"));

        fs::write(
            repo.join(".git/worktrees/wt1/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(git_branch(&wt).as_deref(), Some("@0123456"));

        let plain = dir.path().join("plain");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(git_branch(&plain), None);
    }

    #[test]
    fn task_workspace_defaults_to_task_dir_and_round_trips_updates() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let project = store.create_project("Board", &[]).unwrap();

        let auto_task = store.create_task(&project.id, "Auto ws", "", &[]).unwrap();
        assert_eq!(auto_task.workspace, None);
        assert_eq!(
            store.task_workspace_dir(&auto_task),
            store.task_dir(&auto_task.id)
        );

        let custom_dir = dir.path().join("wt-task-20");
        let custom_str = custom_dir.display().to_string();
        let updated = store
            .update_task_with_handoff(
                &auto_task.id,
                None,
                None,
                Some(&custom_str),
                &[],
                &[],
                &[],
                &[],
                crate::core::OWNER_AUTHOR,
                false,
            )
            .unwrap();
        assert_eq!(updated.workspace.as_deref(), Some(custom_str.as_str()));
        assert_eq!(store.task_workspace_dir(&updated), custom_dir);

        let records = store.read_task(&auto_task.id, 0, None).unwrap();
        assert!(records.iter().any(|r| {
            r.content.get().contains("\"type\":\"task_updated\"")
                && r.content.get().contains(&custom_str)
        }));

        let reset = store
            .update_task_with_handoff(
                &auto_task.id,
                None,
                None,
                Some("  "),
                &[],
                &[],
                &[],
                &[],
                crate::core::OWNER_AUTHOR,
                false,
            )
            .unwrap();
        assert_eq!(reset.workspace, None);
        assert_eq!(store.task_workspace_dir(&reset), store.task_dir(&reset.id));

        let mut policy = store.worker_policy().unwrap();
        assert!(!policy.worktree_prompt);
        policy.worktree_prompt = true;
        store
            .save_worker_policy(&mut policy, crate::core::OWNER_AUTHOR)
            .unwrap();
        assert!(store.worker_policy().unwrap().worktree_prompt);
    }
}
