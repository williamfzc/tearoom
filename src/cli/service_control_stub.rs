//! Non-Unix stub for the local collaboration service control surface.
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::Path;

pub(in crate::cli) fn activate(_: &Path) -> Result<()> {
    bail!("local collaboration service requires Unix")
}

pub(in crate::cli) fn auto_resume(_: &Path) -> Result<bool> {
    bail!("local collaboration service requires Unix")
}

pub(in crate::cli) fn restart_if_running(
    _: &Path,
    _: &str,
    _: &str,
    _: bool,
) -> Result<Option<Value>> {
    bail!("local collaboration service requires Unix")
}

pub(in crate::cli) fn restart_task_if_running(
    _: &Path,
    _: &str,
    _: &str,
    _: bool,
) -> Result<Option<Value>> {
    bail!("local collaboration service requires Unix")
}

pub(in crate::cli) fn run_service() -> Result<()> {
    bail!("local collaboration service requires Unix")
}

pub(in crate::cli) fn service_command(_: &[String]) -> Result<()> {
    bail!("local collaboration service requires Unix")
}
