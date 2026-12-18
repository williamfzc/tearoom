//! Interruptible post-restart reconciliation over live `hc` snapshots.
use crate::collab::dispatch::WakeScheduler;
use crate::collab::inbox::InboxPump;
use crate::collab::panel_name;
use crate::collab::runtime::HcRuntime;
use crate::collab::worker_pump::WorkerPump;
use crate::collab::worker_runtime::WorkerRuntime;
use crate::core::{Worker, WorkerState};
use crate::store::Store;
use anyhow::Result;
use serde_json::Value;
use std::collections::BTreeSet;

/// Reconcile Workers, Wakes, and Bot sessions against one live `hc` snapshot
/// before normal pump ticks may launch new work.
pub(super) fn reconcile_after_hc_restart(
    store: &Store,
    runtime: &HcRuntime,
    ws_label: &str,
    workers: &mut WorkerPump,
    wakes: &mut WakeScheduler,
    inbox: &mut InboxPump,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let snapshot = runtime.workspace_terminals(true)?;
    *workers = WorkerPump::default();
    workers.start(runtime, ws_label)?;

    for worker in store.list_workers(None)? {
        if !worker.stop_requested
            && !matches!(worker.state, WorkerState::Launching | WorkerState::Running)
        {
            continue;
        }
        reconcile_worker(store, runtime, ws_label, &snapshot, &worker)?;
    }

    wakes.reconcile(store, runtime, now)?;

    let (mut live_bot_panels, mut live_addresses) = (BTreeSet::new(), BTreeSet::new());
    for term in snapshot
        .iter()
        .filter(|t| t["state"].as_str() == Some("live"))
    {
        if let Some(addr) = term["address"].as_str() {
            live_addresses.insert(addr.to_owned());
        }
        if term["labels"]["tearoom.workspace"].as_str() == Some(ws_label)
            && term["labels"]["tearoom.bot"].is_string()
        {
            if let Some(name) = term["name"].as_str() {
                live_bot_panels.insert(name.to_owned());
            }
        }
    }
    let mut vanished = Vec::new();
    for m in store
        .bot_mailboxes(None)?
        .into_iter()
        .filter(|m| m.active || m.in_flight)
    {
        if !live_bot_panels.contains(&panel_name(store.root(), &m.project_id, &m.bot_id)?) {
            vanished.push((m.project_id, m.bot_id));
        }
    }
    store.clear_vanished_bot_panels(&vanished)?;
    inbox.retain_knocked_sessions(&live_addresses);
    Ok(())
}

fn reconcile_worker(
    store: &Store,
    runtime: &HcRuntime,
    ws_label: &str,
    snapshot: &[Value],
    worker: &Worker,
) -> Result<()> {
    let matched = snapshot.iter().find(|term| {
        term["labels"]["tearoom.workspace"].as_str() == Some(ws_label)
            && term["labels"]["tearoom.worker"].as_str() == Some(worker.id.as_str())
            && term["labels"]["tearoom.task"].as_str() == Some(worker.task_id.as_str())
    });
    if worker.stop_requested {
        let settled = store.settle_worker(&worker.id, WorkerState::Canceled, None, None, None)?;
        if let Some(addr) = matched.and_then(|t| t["address"].as_str()) {
            if matched.is_some_and(|t| t["state"].as_str() == Some("live")) {
                runtime.stop_worker(addr)?;
            }
            runtime.remove_worker(addr)?;
        }
        return if settled.cleaned_up {
            Ok(())
        } else {
            store.mark_worker_cleaned(&worker.id)
        };
    }
    match matched {
        Some(term) if term["state"].as_str() == Some("live") => {
            if worker.state == WorkerState::Launching && worker.hc_address.is_none() {
                if let Some(addr) = term["address"].as_str() {
                    store.bind_worker_launch(&worker.id, addr, None)?;
                }
            }
            Ok(())
        }
        Some(term) => {
            let exit_code = term["exit_code"].as_i64().map(|v| v as i32);
            let signal = term["signal"].as_i64().map(|v| v as i32);
            let ending = if signal.is_some() || exit_code.is_some_and(|c| c != 0) {
                WorkerState::Failed
            } else if exit_code.is_none() && signal.is_none() {
                match worker.state {
                    WorkerState::Running => WorkerState::Lost,
                    _ => WorkerState::Unconfirmed,
                }
            } else if worker.result_seq.is_some() {
                WorkerState::Done
            } else {
                WorkerState::Empty
            };
            let addr = term["address"].as_str();
            let tail = (ending != WorkerState::Done)
                .then(|| addr.and_then(|a| runtime.diagnostic_tail(a).ok().flatten()))
                .flatten();
            store.settle_worker(&worker.id, ending, exit_code, signal, tail.as_deref())?;
            if let Some(addr) = addr {
                runtime.remove_worker(addr)?;
            }
            store.mark_worker_cleaned(&worker.id)
        }
        None => {
            let ending = match worker.state {
                WorkerState::Running => WorkerState::Lost,
                _ => WorkerState::Unconfirmed,
            };
            store.settle_worker(&worker.id, ending, None, None, None)?;
            store.mark_worker_cleaned(&worker.id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collab::workspace_label;
    use crate::core::{AppendRequest, OWNER_AUTHOR};
    use crate::hc::HcClient;
    use crate::store::workers::WorkerSpawn;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::time::Duration;

    #[test]
    fn reconcile_enforces_cancel_priority_never_relaunches_launching_and_clears_vanished_bots() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["mock".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Work", "", &[]).unwrap();

        let spawn = |key: &str| {
            store
                .spawn_worker(&WorkerSpawn {
                    task: task.id.clone(),
                    command: vec!["mock".into()],
                    cwd: dir.path().display().to_string(),
                    prompt: key.into(),
                    caller_project_id: Some(project.id.clone()),
                    caller_task_id: None,
                    caller_bot_id: Some(bot.id.clone()),
                    idempotency_key: key.into(),
                })
                .unwrap()
        };

        let w_pending = spawn("w-pending");
        let w_launching = spawn("w-launching");
        assert!(store.claim_worker_launch(&w_launching.id).unwrap());
        let w_running = spawn("w-running");
        assert!(store.claim_worker_launch(&w_running.id).unwrap());
        store
            .set_worker_running(&w_running.id, Some("t1"), Some(0), 100)
            .unwrap();
        let w_cancel = spawn("w-cancel");
        assert!(store.claim_worker_launch(&w_cancel.id).unwrap());
        store
            .set_worker_running(&w_cancel.id, Some("t2"), Some(0), 100)
            .unwrap();
        store.stop_worker(&w_cancel.id, "cancel").unwrap();
        let w_finished = spawn("w-finished");
        assert!(store.claim_worker_launch(&w_finished.id).unwrap());

        store
            .append_project(
                &project.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({"text": "hi", "mentions": [&bot.id]}).to_string(),
                    idempotency_key: "m-1",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        let old_box = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        let mut active_box = old_box.clone();
        active_box.panel = panel_name(store.root(), &project.id, &bot.id).unwrap();
        active_box.active = true;
        active_box.in_flight = true;
        active_box.knock_retries = 2;
        assert!(store.update_knock(&old_box, &active_box).unwrap());

        let ws_label = workspace_label(store.root()).unwrap();
        let sock_dir = tempfile::tempdir().unwrap();
        let sock = sock_dir.path().join("hc.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let finished_id = w_finished.id.clone();
        let task_id = task.id.clone();
        let ws_for_srv = ws_label.clone();
        let server = std::thread::spawn(move || {
            let replies = vec![
                json!({"jsonrpc":"2.0","id":1,"result":{"terminals":[
                    {"address":"t9","name":"tr-fin","state":"finished","exit_code":0,"labels":{
                        "tearoom.workspace": ws_for_srv, "tearoom.worker": finished_id, "tearoom.task": task_id
                    }}
                ]}}),
                json!({"jsonrpc":"2.0","id":1,"result":{"terminals":[],"seq":0}}),
                json!({"jsonrpc":"2.0","id":1,"result":{"text":""}}),
                json!({"jsonrpc":"2.0","id":1,"result":{"removed":true}}),
                json!({"jsonrpc":"2.0","id":1,"result":{"terminals":[]}}),
            ];
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                writeln!(stream, "{reply}").unwrap();
            }
        });

        let runtime = HcRuntime {
            client: HcClient::new(&sock).without_autostart(),
            timeout: Duration::from_secs(2),
            workspace_label: Some(ws_label.clone()),
            strict_hc: true,
        };
        let mut workers = WorkerPump::default();
        let mut wakes = WakeScheduler::default();
        let mut inbox = InboxPump::default();
        inbox.knocked_sessions.insert("t-old".into());

        reconcile_after_hc_restart(
            &store,
            &runtime,
            &ws_label,
            &mut workers,
            &mut wakes,
            &mut inbox,
            chrono::Utc::now(),
        )
        .unwrap();
        server.join().unwrap();

        assert_eq!(
            store.get_worker(&w_pending.id).unwrap().unwrap().state,
            WorkerState::Pending
        );
        let l = store.get_worker(&w_launching.id).unwrap().unwrap();
        assert_eq!(l.state, WorkerState::Unconfirmed);
        assert!(l.cleaned_up);
        let r = store.get_worker(&w_running.id).unwrap().unwrap();
        assert_eq!(r.state, WorkerState::Lost);
        assert!(r.cleaned_up);
        let c = store.get_worker(&w_cancel.id).unwrap().unwrap();
        assert_eq!(c.state, WorkerState::Canceled);
        assert!(c.cleaned_up);
        let f = store.get_worker(&w_finished.id).unwrap().unwrap();
        assert_eq!(f.state, WorkerState::Empty);
        assert!(f.cleaned_up);

        let cleared = store
            .bot_mailboxes(Some(&project.id))
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert!(!cleared.active);
        assert!(!cleared.in_flight);
        assert_eq!(cleared.knock_retries, 0);
        assert_eq!(cleared.unread, 5);
        assert!(inbox.knocked_sessions.is_empty());
    }
}
