//! Format-4 metadata for catalog Rooms and their optional execution directory.

use super::{encoding::replace, validate_name, Store};
use anyhow::{bail, Context, Result};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

impl Store {
    pub(super) fn validate_display_name(&self, name: &str) -> Result<()> {
        if self.is_task_catalog() {
            Self::validate_task_title(name)
        } else {
            validate_name(name)
        }
    }

    pub(crate) fn validate_task_title(name: &str) -> Result<()> {
        if name.trim().is_empty() || name.contains('\0') {
            bail!("task title must be non-empty and cannot contain a null character");
        }
        Ok(())
    }

    pub(super) fn room_birth_id(&self, name: &str, staging: &Path) -> Result<String> {
        if !self.is_task_catalog() {
            return Ok(name.to_owned());
        }
        let suffix = staging
            .file_name()
            .and_then(|part| part.to_str())
            .context("invalid staged Room name")?;
        Ok(format!("task-{}", suffix.trim_start_matches('.')))
    }

    pub(crate) fn task_directory(&self, room: &str) -> Result<Option<PathBuf>> {
        let _lock = self.lock(false)?;
        let path = self.task_directory_file(room)?;
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                let directory: PathBuf = serde_json::from_slice(&fs::read(&path)?)
                    .with_context(|| format!("read {}", path.display()))?;
                if !directory.is_absolute() {
                    bail!("task {room:?} has an invalid execution directory");
                }
                Ok(Some(directory))
            }
            Ok(_) => bail!("{} must be a regular file", path.display()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn set_task_directory(&self, room: &str, directory: &Path) -> Result<()> {
        let _lock = self.lock(true)?;
        let path = self.task_directory_file(room)?;
        replace(&path, &serde_json::to_vec(directory)?)
    }

    fn task_directory_file(&self, room: &str) -> Result<PathBuf> {
        if !self.is_task_catalog() {
            bail!("task directory binding requires the task list Store");
        }
        validate_name(room)?;
        let parent = self.root.join("rooms").join(room);
        if !fs::symlink_metadata(&parent).is_ok_and(|meta| meta.is_dir())
            || fs::canonicalize(&parent)? != parent
        {
            bail!("task {room:?}: missing or invalid Room directory");
        }
        self.require_room(room)?;
        Ok(parent.join("task-directory.json"))
    }
}
