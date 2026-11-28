//! Explicit project registration for the desktop app.
//! Only roots selected by a person or created by the app enter the dashboard.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tearoom::store::Store;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecentProject {
    pub root: PathBuf,
    pub name: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    /// Roots explicitly registered by the user or an in-app project action.
    #[serde(default)]
    explicit: Vec<PathBuf>,
    /// Git primary checkouts chosen through the task directory picker.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    repositories: Vec<PathBuf>,
    /// Pre-explicit-registration history. It may contain automatic discovery
    /// results, so it is preserved for recovery but is never opened.
    #[serde(default)]
    known: Vec<PathBuf>,
    /// Single-root format from earlier builds; this was an explicit picker
    /// selection and can therefore be migrated into `explicit` on save.
    #[serde(default)]
    root: Option<PathBuf>,
    /// Coding agent ids already auto-bootstrapped into the task Store so user
    /// deletions are never resurrected on the next launch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bootstrapped_agents: Vec<String>,
}

fn read_saved(config_path: &Path) -> Saved {
    let Ok(data) = std::fs::read(config_path) else {
        return Saved::default();
    };
    serde_json::from_slice(&data).unwrap_or_default()
}

/// Explicitly registered project roots. Legacy automatic history is not part
/// of this result and is intentionally left untouched on disk.
pub fn load_known(config_path: &Path) -> Vec<PathBuf> {
    let saved = read_saved(config_path);
    let mut known = saved.explicit;
    if let Some(root) = saved.root {
        if !known.iter().any(|k| k == &root) {
            known.push(root);
        }
    }
    known
}

static WORKSPACE_HISTORY: Mutex<()> = Mutex::new(());

fn save_known(config_path: &Path, known: &[PathBuf]) -> Result<()> {
    let mut saved = read_saved(config_path);
    saved.explicit = known.to_vec();
    // A legacy root has now been copied into the explicit list. Keep the
    // legacy `known` history, but stop treating the single root as live data.
    saved.root = None;
    write_saved(config_path, &saved)
}

fn write_saved(config_path: &Path, saved: &Saved) -> Result<()> {
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let data = serde_json::to_vec(saved)?;
    let token = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let staged = config_path.with_extension(format!("new-{}-{token}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let write = file.write_all(&data);
    drop(file);
    let result = write.and_then(|()| std::fs::rename(&staged, config_path));
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result.with_context(|| format!("cannot write {}", config_path.display()))
}

pub fn add_known(config_path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let _guard = WORKSPACE_HISTORY.lock().unwrap();
    let mut known = load_known(config_path);
    if !known.iter().any(|k| k == root) {
        known.push(root.to_path_buf());
    }
    save_known(config_path, &known)?;
    Ok(known)
}

pub fn remember_repository(config_path: &Path, root: &Path) -> Result<()> {
    let _guard = WORKSPACE_HISTORY.lock().unwrap();
    let mut saved = read_saved(config_path);
    if saved
        .repositories
        .first()
        .is_some_and(|first| first == root)
    {
        return Ok(());
    }
    saved.repositories.retain(|repository| repository != root);
    saved.repositories.insert(0, root.to_path_buf());
    saved.repositories.truncate(20);
    write_saved(config_path, &saved)
}

/// Read the explicitly selected Git roots without probing any checkout.
pub fn recent_repositories(config_path: &Path) -> Vec<RecentProject> {
    read_saved(config_path)
        .repositories
        .into_iter()
        .map(|root| RecentProject {
            name: lexical_display(&root),
            root,
        })
        .collect()
}

/// Agent ids previously auto-created in the task Store.
pub fn load_bootstrapped_agents(config_path: &Path) -> Vec<String> {
    read_saved(config_path).bootstrapped_agents
}

/// Record newly auto-bootstrapped agent ids without creating them twice later.
pub fn record_bootstrapped_agents(config_path: &Path, ids: &[String]) -> Result<()> {
    let _guard = WORKSPACE_HISTORY.lock().unwrap();
    let mut saved = read_saved(config_path);
    let mut changed = false;
    for id in ids {
        if !saved.bootstrapped_agents.iter().any(|known| known == id) {
            saved.bootstrapped_agents.push(id.clone());
            changed = true;
        }
    }
    if changed {
        write_saved(config_path, &saved)?;
    }
    Ok(())
}

/// Legacy discovery history offered as a lexical-only chooser. These paths
/// are not opened or canonicalized until a person explicitly opens one.
pub fn recent_projects(config_path: &Path, registered: &[PathBuf]) -> Vec<RecentProject> {
    let saved = read_saved(config_path);
    let mut seen = Vec::new();
    let mut recent = Vec::new();
    for root in saved.known {
        if root.as_os_str().is_empty()
            || registered.iter().any(|registered| registered == &root)
            || seen.iter().any(|known| known == &root)
        {
            continue;
        }
        seen.push(root.clone());
        recent.push(RecentProject {
            name: lexical_display(&root),
            root,
        });
    }
    recent
}

fn lexical_display(root: &Path) -> String {
    let relative = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(|home| root.strip_prefix(home).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| root.to_path_buf());
    let display = relative
        .to_string_lossy()
        .trim_start_matches('/')
        .to_owned();
    if display.is_empty() {
        root.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string())
    } else {
        display
    }
}

/// Open only the exact registered root. Unlike `Store::open`, this never
/// accepts a child path by walking upward to a parent project's marker.
pub fn open_exact(root: &Path) -> Result<Store> {
    if !root.join(".tearoom").is_dir() {
        anyhow::bail!(
            "registered project has no .tearoom marker: {}",
            root.display()
        );
    }
    let expected_root = std::fs::canonicalize(root)?;
    let store = Store::open(root)?;
    let actual_root = store
        .root()
        .parent()
        .context("workspace marker has no parent directory")?;
    if actual_root != expected_root {
        anyhow::bail!(
            "registered project resolved to a different root: {}",
            actual_root.display()
        );
    }
    Ok(store)
}

/// Validate an exact registered root and return its canonical project path.
pub fn validate_exact_candidate(root: &Path) -> Result<PathBuf> {
    let store = open_exact(root)?;
    store
        .root()
        .parent()
        .map(Path::to_path_buf)
        .context("workspace marker has no parent directory")
}

/// Validate a manually picked folder by opening it; report the workspace
/// directory (the parent of the `.tearoom` marker) so a subfolder works.
pub fn validate_candidate(start: &Path) -> Result<PathBuf> {
    let store = Store::open(start)?;
    store
        .root()
        .parent()
        .map(Path::to_path_buf)
        .context("workspace marker has no parent directory")
}

/// Resolve a picked folder. Existing workspaces resolve to their marker's
/// parent, including when the picker landed in a nested directory. A new
/// folder is only canonicalized; the caller decides when it becomes known.
pub fn pick_candidate(start: &Path, allow_new: bool) -> Result<PathBuf> {
    match Store::find(start) {
        Ok(_) => validate_candidate(start),
        Err(error) if allow_new && error.to_string().contains("no workspace") => {
            std::fs::canonicalize(start)
                .with_context(|| format!("cannot resolve picked folder {}", start.display()))
        }
        Err(error) => Err(error),
    }
}

/// Resolve a folder and initialize its Store when it is a new workspace.
/// Existing markers, including markers found above a nested path, are never
/// replaced or reinitialized.
pub fn ensure_workspace(start: &Path) -> Result<PathBuf> {
    let root = pick_candidate(start, true)?;
    match Store::open(&root) {
        Ok(_) => Ok(root),
        Err(error) if error.to_string().contains("no workspace") => {
            Store::init(&root)?;
            std::fs::canonicalize(&root).context("cannot resolve initialized workspace")
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_single_root_is_an_explicit_registration() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(&config, br#"{"root":"/tmp/somewhere"}"#).unwrap();
        let known = load_known(&config);
        assert_eq!(known, vec![PathBuf::from("/tmp/somewhere")]);
    }

    #[test]
    fn legacy_discovery_history_is_preserved_but_not_registered() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            br#"{"known":["/tmp/previously-swept"],"explicit":[]}"#,
        )
        .unwrap();
        assert!(load_known(&config).is_empty());
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
        assert_eq!(saved["known"][0], "/tmp/previously-swept");
    }

    #[test]
    fn adding_a_root_migrates_single_root_without_deleting_legacy_history() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("workspace.json");
        std::fs::write(
            &config,
            br#"{"root":"/tmp/legacy-explicit","known":["/tmp/previously-swept"]}"#,
        )
        .unwrap();
        let roots = add_known(&config, Path::new("/tmp/new-explicit")).unwrap();
        assert_eq!(
            roots,
            vec![
                PathBuf::from("/tmp/legacy-explicit"),
                PathBuf::from("/tmp/new-explicit")
            ]
        );
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
        assert!(saved["root"].is_null());
        assert_eq!(saved["explicit"][0], "/tmp/legacy-explicit");
        assert_eq!(saved["known"][0], "/tmp/previously-swept");
    }

    #[test]
    fn multiple_explicit_roots_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("workspace.json");
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        add_known(&config, &first).unwrap();
        add_known(&config, &second).unwrap();

        assert_eq!(load_known(&config), vec![first, second]);
    }

    #[test]
    fn recent_projects_are_lexical_ordered_deduped_and_exclude_registered_roots() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("workspace.json");
        let first = dir.path().join("first");
        let registered = dir.path().join("registered");
        let second = dir.path().join("second");
        std::fs::write(
            &config,
            serde_json::json!({ "known": [first, registered, first, second] }).to_string(),
        )
        .unwrap();

        let recent = recent_projects(&config, std::slice::from_ref(&registered));
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].root, dir.path().join("first"));
        assert_eq!(recent[1].root, dir.path().join("second"));
        assert!(recent.iter().all(|project| !project.name.is_empty()));
    }

    #[test]
    fn picking_a_plain_folder_can_leave_it_unregistered() {
        let dir = tempfile::tempdir().unwrap();
        let picked = dir.path().join("new");
        std::fs::create_dir(&picked).unwrap();
        assert_eq!(
            pick_candidate(&picked, true).unwrap(),
            std::fs::canonicalize(picked).unwrap()
        );
    }

    #[test]
    fn picking_nested_workspace_returns_the_workspace_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let store = Store::init(&root).unwrap();
        store.create_room("lobby", "").unwrap();
        let nested = root.join("nested");
        std::fs::create_dir(&nested).unwrap();
        assert_eq!(
            pick_candidate(&nested, true).unwrap(),
            std::fs::canonicalize(root).unwrap()
        );
    }
}
