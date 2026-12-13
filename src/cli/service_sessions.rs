//! Runtime session inspection and narrowly scoped cleanup through the hc boundary.
use crate::{collab::workspace_label, core::Worker, hc::HcClient, store::Store};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(3);

fn list(client: &HcClient, all: bool) -> Result<Vec<Value>> {
    let value = client.call_existing("terminal.list", json!({"all": all}), TIMEOUT)?;
    serde_json::from_value(value["terminals"].clone()).context("invalid hc terminal list")
}

fn classify(term: &Value, workspace: &str, workers: &[Worker]) -> Value {
    let name = term["name"].as_str().unwrap_or("");
    let address = term["address"].as_str().unwrap_or("");
    let labels = &term["labels"];
    let worker_id = labels["tearoom.worker"].as_str();
    let task = labels["tearoom.task"].as_str();
    let owned = labels["tearoom.workspace"].as_str() == Some(workspace);
    let worker = workers.iter().find(|w| {
        Some(w.id.as_str()) == worker_id && Some(w.task_id.as_str()) == task && w.panel == name
    });
    let (kind, detail) = if name == "tearoom-service" {
        ("service", String::new())
    } else if owned
        && worker_id.is_some()
        && task.is_some()
        && name == format!("tr-{}", worker_id.unwrap())
    {
        if worker.is_some_and(|w| w.state.active()) {
            (
                "worker",
                format!("{} · {}", task.unwrap(), worker.unwrap().state.as_str()),
            )
        } else {
            (
                "orphan",
                format!(
                    "{} · {}",
                    task.unwrap(),
                    worker.map_or("untracked", |w| w.state.as_str())
                ),
            )
        }
    } else if owned && labels["tearoom.bot"].is_string() {
        (
            "bot",
            format!(
                "{} · {}",
                labels["tearoom.project"]
                    .as_str()
                    .or_else(|| labels["tearoom.task"].as_str())
                    .unwrap_or(""),
                labels["tearoom.bot"].as_str().unwrap_or("")
            ),
        )
    } else {
        ("external", String::new())
    };
    json!({"address": address, "name": name, "kind": kind, "detail": detail})
}

pub(super) fn sessions() -> Result<Vec<Value>> {
    let store = Store::open_default()?;
    let workspace = workspace_label(store.root())?;
    let client = HcClient::from_env()?;
    let terminals = list(&client, false)?;
    let workers = store.list_workers(None)?;
    Ok(terminals
        .iter()
        .map(|t| classify(t, &workspace, &workers))
        .collect())
}

pub(super) fn kill_orphan(address: &str) -> Result<Value> {
    if address.is_empty() {
        bail!("terminal address is required");
    }
    let store = Store::open_default()?;
    let workspace = workspace_label(store.root())?;
    let client = HcClient::from_env()?;
    let terminals = list(&client, false)?;
    let terminal = terminals
        .iter()
        .find(|t| t["address"] == address)
        .context("live terminal not found")?;
    let workers = store.list_workers(None)?;
    if classify(terminal, &workspace, &workers)["kind"] != "orphan" {
        bail!("terminal is not a verified orphan Worker");
    }
    client.call_existing("terminal.kill", json!({"terminal": address}), TIMEOUT)?;
    let _ = client.call_existing("terminal.rm", json!({"terminal": address}), TIMEOUT);
    Ok(json!({"killed": address}))
}

pub(super) fn clean_finished() -> Result<Value> {
    let store = Store::open_default()?;
    let workspace = workspace_label(store.root())?;
    let client = HcClient::from_env()?;
    clean_finished_for_workspace(&client, &workspace)
}

fn clean_finished_for_workspace(client: &HcClient, workspace: &str) -> Result<Value> {
    let terminals = list(client, true)?;
    let mut removed = 0;
    let mut errors = Vec::new();
    for terminal in terminals.iter().filter(|t| {
        t["state"] == "finished"
            && crate::collab::runtime::is_workspace_terminal(t, Some(workspace))
    }) {
        let Some(address) = terminal["address"].as_str() else {
            continue;
        };
        match client.call_existing("terminal.rm", json!({"terminal": address}), TIMEOUT) {
            Ok(_) => removed += 1,
            Err(e) => errors.push(format!("{address}: {e}")),
        }
    }
    Ok(json!({"removed": removed, "errors": errors}))
}

/// Best-effort removal of finished Tearoom-owned `hc` records after `service stop`.
/// Never starts `hc` and never touches external terminals.
pub(super) fn clean_finished_tearoom(workspace_label: Option<&str>, wait_service_exit: bool) {
    let Ok(client) = HcClient::from_env() else {
        return;
    };
    if wait_service_exit {
        let deadline = std::time::Instant::now() + Duration::from_millis(800);
        while std::time::Instant::now() < deadline {
            let Ok(live) = list(&client, false) else {
                return;
            };
            let service_live = live
                .iter()
                .any(|t| t["labels"]["tearoom.service"].as_str() == Some("global"));
            if !service_live {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let Ok(terminals) = list(&client, true) else {
        return;
    };
    for terminal in terminals.iter().filter(|t| {
        t["state"] == "finished" && crate::collab::runtime::is_tearoom_terminal(t, workspace_label)
    }) {
        if let Some(address) = terminal["address"].as_str() {
            let _ = client.call_existing("terminal.rm", json!({"terminal": address}), TIMEOUT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker(state: &str) -> Worker {
        serde_json::from_value(json!({
            "id":"w-123", "task_id":"task", "caller_project_id":null,
            "caller_bot_id":null, "command":[], "cwd":"/", "panel":"tr-w-123",
            "hc_address":null, "baseline_turn":null, "state":state,
            "stop_requested":false, "prompt_seq":0, "result_seq":null,
            "diagnostic_tail":null, "exit_code":null, "signal":null, "error":"",
            "created":"", "started_ms":null, "finished_ms":null, "cleaned_up":false
        }))
        .unwrap()
    }

    #[test]
    fn orphan_classification_requires_identity_and_protects_launching() {
        let term = json!({"address":"t1", "name":"tr-w-123", "labels": {
            "tearoom.workspace":"workspace", "tearoom.task":"task", "tearoom.worker":"w-123"
        }});
        assert_eq!(
            classify(&term, "workspace", &[worker("launching")])["kind"],
            "worker"
        );
        assert_eq!(
            classify(&term, "workspace", &[worker("running")])["kind"],
            "worker"
        );
        assert_eq!(
            classify(&term, "workspace", &[worker("unconfirmed")])["kind"],
            "orphan"
        );
        assert_eq!(classify(&term, "workspace", &[])["kind"], "orphan");
        assert_eq!(classify(&term, "other", &[])["kind"], "external");
        assert_eq!(
            classify(&json!({"name":"tr-w-123"}), "workspace", &[])["kind"],
            "external"
        );
        assert_eq!(
            classify(&json!({"name":"tearoom-service"}), "workspace", &[])["kind"],
            "service"
        );
    }
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::thread;

    #[test]
    fn cleanup_finished_removes_only_finished_records_for_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hc.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let server = thread::spawn(move || {
            let mut calls = Vec::new();
            for reply in [
                json!({"jsonrpc":"2.0","id":1,"result":{"terminals":[
                    {"address":"external","state":"finished","labels":{"herdr.space":"s1"}},
                    {"address":"other-workspace","state":"finished","labels":{"tearoom.workspace":"ws-other"}},
                    {"address":"current-workspace","state":"finished","labels":{"tearoom.workspace":"ws-current"}},
                    {"address":"live-current","state":"live","labels":{"tearoom.workspace":"ws-current"}}
                ]}}),
                json!({"jsonrpc":"2.0","id":1,"result":{"removed":true}}),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                calls.push(serde_json::from_str::<Value>(&line).unwrap());
                writeln!(stream, "{reply}").unwrap();
            }
            calls
        });
        let client = HcClient::new(socket);

        let result = clean_finished_for_workspace(&client, "ws-current").unwrap();

        assert_eq!(result["removed"], 1);
        let calls = server.join().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0]["method"], "terminal.list");
        assert_eq!(calls[1]["method"], "terminal.rm");
        assert_eq!(calls[1]["params"]["terminal"], "current-workspace");
    }
}
