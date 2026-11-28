//! Local task catalog use cases over the normal Room and Record Store.

use crate::core::Room;
use crate::{mentions, store::Store};
use anyhow::{bail, Context, Result};
use serde_json::value::RawValue;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The same per-user task list is visible to the desktop and CLI.
pub fn root() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TEAROOM_TASK_HOME") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            bail!("TEAROOM_TASK_HOME must be an absolute path");
        }
        return Ok(path);
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/state"))
        })
        .context("cannot locate user state directory (set TEAROOM_TASK_HOME)")?;
    Ok(base.join("tearoom/tasks"))
}

pub fn is_catalog(store: &Store) -> bool {
    store.is_task_catalog()
}

pub fn open() -> Result<Option<Store>> {
    open_exact(&root()?)
}

fn open_exact(workspace: &Path) -> Result<Option<Store>> {
    let marker_dir = workspace.join(".tearoom");
    match fs::symlink_metadata(&marker_dir) {
        Ok(metadata) if metadata.is_dir() => (),
        Ok(_) => bail!("{} must be a real directory", marker_dir.display()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let store = Store::open(workspace)?;
    if !is_catalog(&store) {
        bail!(
            "{} is a workspace, not a task list Store",
            workspace.display()
        );
    }
    Ok(Some(store))
}

pub fn ensure() -> Result<Store> {
    ensure_at(&root()?)
}

fn ensure_at(workspace: &Path) -> Result<Store> {
    if let Some(store) = open_exact(workspace)? {
        return Ok(store);
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(workspace)?;
    match Store::init_task_catalog(workspace) {
        Ok(store) => Ok(store),
        Err(error) => {
            // Two first launches can race. Only a valid catalog wins the race.
            open_exact(workspace)?.ok_or(error)
        }
    }
}

/// Creates an unstaffed Room and adds an optional shared note without dispatch.
pub fn create(title: &str, note: Option<&str>, author: &str) -> Result<Room> {
    Store::validate_task_title(title)?;
    let content = note
        .filter(|text| !text.trim().is_empty())
        .map(|text| RawValue::from_string(serde_json::to_string(text)?))
        .transpose()?;
    ensure()?.create_room_with_note(title, "", content.map(|content| (author, content)))
}

/// Returns the saved directory or the durable managed directory if it already exists.
/// An explicit binding remains visible even if the directory has gone missing.
pub fn binding(store: &Store, room: &str) -> Result<Option<PathBuf>> {
    if let Some(path) = store.task_directory(room)? {
        return Ok(Some(path));
    }
    let path = managed_directory_path(store, room)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => Ok(Some(real_directory(&path)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Changes the directory for future launches. The Room and active runs are unchanged.
pub fn bind(store: &Store, room: &str, directory: &Path) -> Result<PathBuf> {
    catalog_workspace(store)?;
    if !directory.is_absolute() {
        bail!("task execution directory must be an absolute path");
    }
    let directory = fs::canonicalize(directory).with_context(|| {
        format!(
            "task execution directory {} is unavailable",
            directory.display()
        )
    })?;
    if !directory.is_dir() {
        bail!("{} is not a directory", directory.display());
    }
    store.set_task_directory(room, &directory)?;
    Ok(directory)
}

/// Revalidate a saved path for a new launch, without allocating a directory.
pub fn launch_binding(store: &Store, room: &str) -> Result<Option<PathBuf>> {
    binding(store, room)?
        .map(|path| {
            if path.is_dir() && fs::canonicalize(&path).ok().as_ref() == Some(&path) {
                Ok(path)
            } else {
                bail!(
                    "task directory is unavailable: {}; bind it again before starting the Agent",
                    path.display()
                )
            }
        })
        .transpose()
}

/// Where this task's managed directory lives, whether or not it exists yet.
/// Never creates anything.
pub fn managed_directory_path(store: &Store, room: &str) -> Result<PathBuf> {
    // The metadata read validates that `room` is an existing canonical Room id.
    store.task_directory(room)?;
    Ok(catalog_workspace(store)?.join("work").join(room))
}

/// Allocates a stable file directory only when a task needs a local execution location.
pub fn managed_directory(store: &Store, room: &str) -> Result<PathBuf> {
    let path = managed_directory_path(store, room)?;
    let work = ensure_directory(path.parent().context("managed directory has no parent")?)?;
    ensure_directory(&work.join(room))
}

pub fn bot_home(store: &Store, role: &str) -> Result<PathBuf> {
    let path = bot_home_path(store, role)?;
    let bots = ensure_directory(path.parent().context("Bot home has no parent")?)?;
    ensure_directory(&bots.join(role))
}

/// Returns an existing Bot home without creating directories or changing the Store.
pub fn existing_bot_home(store: &Store, role: &str) -> Result<Option<PathBuf>> {
    let path = bot_home_path(store, role)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() => Ok(Some(real_directory(&path)?)),
        Ok(_) => bail!(
            "{} must be a real directory inside the task list",
            path.display()
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn bot_home_path(store: &Store, role: &str) -> Result<PathBuf> {
    if !mentions::valid_role_name(role) {
        bail!("invalid Bot name {role:?}");
    }
    Ok(catalog_workspace(store)?.join("bots").join(role))
}

fn catalog_workspace(store: &Store) -> Result<&Path> {
    if !is_catalog(store) {
        bail!("operation requires the task list Store");
    }
    if !fs::symlink_metadata(store.root())?.is_dir() {
        bail!("task Store must be a real directory");
    }
    store.root().parent().context("task Store has no parent")
}

fn ensure_directory(path: &Path) -> Result<PathBuf> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error).with_context(|| format!("create {}", path.display())),
    }
    real_directory(path)
}

fn real_directory(path: &Path) -> Result<PathBuf> {
    let actual = fs::canonicalize(path).with_context(|| format!("resolve {}", path.display()))?;
    if actual != path || !actual.is_dir() {
        bail!(
            "{} must be a real directory inside the task list",
            path.display()
        );
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task list Store in a temporary home with one To do.
    fn catalog() -> (tempfile::TempDir, Store, String) {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::init_task_catalog(temp.path()).unwrap();
        let room = store.create_room("Review", "").unwrap();
        (temp, store, room.id)
    }

    #[test]
    fn managed_path_is_pure_until_a_launch_allocates_it() {
        let (temp, store, room) = catalog();
        let expected = temp.path().canonicalize().unwrap().join("work").join(&room);
        assert_eq!(managed_directory_path(&store, &room).unwrap(), expected);
        assert!(!expected.exists(), "the accessor must not create anything");
        assert!(managed_directory_path(&store, "missing-room").is_err());
        assert_eq!(managed_directory(&store, &room).unwrap(), expected);
        assert_eq!(binding(&store, &room).unwrap(), Some(expected));
    }

    #[test]
    fn bot_home_is_one_real_directory_per_valid_name() {
        let (temp, store, _room) = catalog();
        let other = tempfile::tempdir().unwrap();
        let project = Store::init(other.path()).unwrap();
        assert!(bot_home(&project, "builder").is_err());
        assert!(bot_home(&store, "not a name").is_err());
        assert!(!temp.path().join("bots").exists());
        assert_eq!(existing_bot_home(&store, "builder").unwrap(), None);
        let home = bot_home(&store, "builder").unwrap();
        assert_eq!(
            home,
            temp.path().canonicalize().unwrap().join("bots/builder")
        );
        assert!(home.is_dir());
        assert_eq!(
            existing_bot_home(&store, "builder").unwrap(),
            Some(home.clone())
        );
        assert_eq!(bot_home(&store, "builder").unwrap(), home);
    }
}
