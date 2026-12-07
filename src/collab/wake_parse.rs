//! Parsing helpers for `wake.run` and `wake.worker` sub-objects, kept beside
//! `wake_validation.rs` so each validation file stays small and readable.
use crate::collab::wakes::{refuse, WakeNotify, WakeRefusal, WakeRun, WakeWorkerSpec};
use serde_json::Value;
use std::path::{Component, Path};

pub(super) fn parse_run(value: Option<&Value>) -> Result<Option<WakeRun>, WakeRefusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Value::Object(obj) = value else {
        return Err(refuse("run must be an object"));
    };
    let command = string_argv(obj.get("command"))
        .ok_or_else(|| refuse("run.command must be a non-empty array of non-empty strings"))?;
    let cwd = match obj.get("cwd") {
        None => None,
        Some(Value::String(cwd)) if !cwd.trim().is_empty() && cwd_stays_in_files_dir(cwd) => {
            Some(cwd.clone())
        }
        Some(_) => return Err(refuse(
            "run.cwd must be an absolute path or a relative path under the Project files directory",
        )),
    };
    let timeout_secs = match parse_seconds(obj.get("timeout_secs"), "run.timeout_secs")? {
        None => None,
        Some(secs) if secs >= 1 => Some(secs as u64),
        Some(_) => {
            return Err(refuse(
                "run.timeout_secs must be a positive whole number of seconds",
            ))
        }
    };
    Ok(Some(WakeRun {
        command,
        cwd,
        timeout_secs,
    }))
}

pub(super) fn parse_worker(
    value: Option<&Value>,
    is_routine: bool,
) -> Result<Option<WakeWorkerSpec>, WakeRefusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Value::Object(obj) = value else {
        return Err(refuse("worker must be an object"));
    };
    let command = string_argv(obj.get("command"))
        .ok_or_else(|| refuse("worker.command must be a non-empty array of non-empty strings"))?;
    let prompt = obj
        .get("prompt")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| refuse("worker.prompt must be a non-empty string"))?
        .to_owned();
    let cwd = match obj.get("cwd") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.trim().is_empty() && cwd_stays_in_files_dir(s) => {
            Some(s.clone())
        }
        Some(_) => {
            return Err(refuse(
                "worker.cwd must be an absolute path or relative to files",
            ))
        }
    };
    let notify = match obj.get("notify") {
        None | Some(Value::Null) => {
            if is_routine {
                WakeNotify::OnFailure
            } else {
                WakeNotify::Always
            }
        }
        Some(Value::String(s)) if s == "always" => WakeNotify::Always,
        Some(Value::String(s)) if s == "on_failure" => WakeNotify::OnFailure,
        Some(Value::String(s)) if s == "never" => WakeNotify::Never,
        Some(_) => return Err(refuse("worker.notify must be always, on_failure, or never")),
    };
    Ok(Some(WakeWorkerSpec {
        command,
        cwd,
        prompt,
        notify,
    }))
}

pub(super) fn parse_seconds(
    value: Option<&Value>,
    field: &str,
) -> Result<Option<i64>, WakeRefusal> {
    let Some(value) = value else {
        return Ok(None);
    };
    let whole = |f: f64| (f.fract() == 0.0 && f.abs() <= 9.0e15).then_some(f as i64);
    value
        .as_i64()
        .or_else(|| value.as_f64().and_then(whole))
        .map(Some)
        .ok_or_else(|| refuse(format!("{field} must be a whole number of seconds")))
}

fn string_argv(value: Option<&Value>) -> Option<Vec<String>> {
    let Value::Array(items) = value? else {
        return None;
    };
    items
        .iter()
        .map(|item| item.as_str().filter(|w| !w.is_empty()).map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .filter(|cmd| !cmd.is_empty())
}

fn cwd_stays_in_files_dir(cwd: &str) -> bool {
    let mut depth = 0i32;
    for component in Path::new(cwd).components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir => return false,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    true
}
