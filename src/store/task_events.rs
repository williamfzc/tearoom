//! Task status and Worker event payloads and transactional append helpers.
use super::streams::{append_tx, used_key_tx, Stream};
use super::workers::WorkerSpawn;
use crate::core::{AppendRequest, TaskStatus, Worker, WorkerState, RUNTIME_AUTHOR};
use anyhow::Result;
use chrono::DateTime;
use rusqlite::Transaction;
use serde_json::{json, Map, Value};

/// Causal context attached to a `task_status` transition Record.
#[derive(Clone, Debug, Default)]
pub(crate) struct TaskStatusMeta<'a> {
    pub trigger: &'a str,
    pub wake_seq: Option<u64>,
    pub wake_occurrence: Option<u64>,
    pub woke: &'a [String],
    pub stopped_workers: &'a [String],
    pub canceled_wake: Option<u64>,
}

pub(crate) fn task_status_json(
    from: TaskStatus,
    to: TaskStatus,
    note: &str,
    meta: &TaskStatusMeta<'_>,
) -> String {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("task_status"));
    obj.insert("from".into(), json!(from.as_str()));
    obj.insert("to".into(), json!(to.as_str()));
    obj.insert("text".into(), json!(note));
    let trigger = if meta.trigger.is_empty() {
        "manual"
    } else {
        meta.trigger
    };
    obj.insert("trigger".into(), json!(trigger));
    if let Some(seq) = meta.wake_seq {
        obj.insert("wake_seq".into(), json!(seq));
    }
    if let Some(occ) = meta.wake_occurrence {
        obj.insert("wake_occurrence".into(), json!(occ));
    }
    if !meta.woke.is_empty() {
        obj.insert("woke".into(), json!(meta.woke));
    }
    if !meta.stopped_workers.is_empty() {
        obj.insert("stopped_workers".into(), json!(meta.stopped_workers));
    }
    if let Some(seq) = meta.canceled_wake {
        obj.insert("canceled_wake".into(), json!(seq));
    }
    Value::Object(obj).to_string()
}

pub(crate) fn worker_spawn_json(
    id: &str,
    req: &WorkerSpawn,
    notify: Option<&str>,
    wake_source: Option<(u64, u64)>,
) -> String {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_spawn"));
    obj.insert("worker_id".into(), json!(id));
    obj.insert("command".into(), json!(req.command));
    obj.insert("cwd".into(), json!(req.cwd));
    obj.insert("prompt".into(), json!(req.prompt));
    if let Some(bot) = &req.caller_bot_id {
        obj.insert("caller_bot_id".into(), json!(bot));
    }
    if let Some(policy) = notify {
        obj.insert("notify".into(), json!(policy));
    }
    if let Some((seq, occ)) = wake_source {
        obj.insert("wake_seq".into(), json!(seq));
        obj.insert("wake_occurrence".into(), json!(occ));
    }
    Value::Object(obj).to_string()
}

pub(crate) fn append_worker_started_tx(
    tx: &Transaction<'_>,
    worker: &Worker,
    started_ms: i64,
) -> Result<()> {
    let key = format!("worker-start:{}", worker.id);
    if used_key_tx(tx, Stream::Task, &worker.task_id, RUNTIME_AUTHOR, &key)?.is_some() {
        return Ok(());
    }
    let queue_wait_ms = DateTime::parse_from_rfc3339(&worker.created)
        .ok()
        .map(|ts| started_ms.saturating_sub(ts.timestamp_millis()));
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_started"));
    obj.insert("worker_id".into(), json!(worker.id));
    obj.insert("command".into(), json!(worker.command));
    obj.insert("panel".into(), json!(worker.panel));
    if let Some(wait) = queue_wait_ms {
        obj.insert("queue_wait_ms".into(), json!(wait));
    }
    append_tx(
        tx,
        Stream::Task,
        &worker.task_id,
        AppendRequest {
            author: RUNTIME_AUTHOR,
            content: &Value::Object(obj).to_string(),
            idempotency_key: &key,
            allow_runtime_author: true,
        },
    )?;
    Ok(())
}

pub(crate) fn append_worker_stop_requested_tx(
    tx: &Transaction<'_>,
    worker: &Worker,
    author: &str,
    reason: &str,
) -> Result<()> {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_stop_requested"));
    obj.insert("worker_id".into(), json!(worker.id));
    obj.insert("command".into(), json!(worker.command));
    if !reason.trim().is_empty() {
        obj.insert("reason".into(), json!(reason.trim()));
    }
    append_tx(
        tx,
        Stream::Task,
        &worker.task_id,
        AppendRequest {
            author,
            content: &Value::Object(obj).to_string(),
            idempotency_key: "",
            allow_runtime_author: true,
        },
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn worker_done_json(
    worker: &Worker,
    ending: WorkerState,
    exit_code: Option<i32>,
    signal: Option<i32>,
    result_seq: Option<u64>,
    duration_ms: Option<i64>,
    text: &str,
    diagnostic: Option<&str>,
    woke: &[String],
    notify_policy: Option<&str>,
    notify_suppressed: Option<&str>,
) -> String {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_done"));
    obj.insert("worker_id".into(), json!(worker.id));
    obj.insert("command".into(), json!(worker.command));
    obj.insert("ending".into(), json!(ending.as_str()));
    obj.insert("result_seq".into(), json!(result_seq));
    obj.insert("exit_code".into(), json!(exit_code));
    if let Some(sig) = signal {
        obj.insert("signal".into(), json!(sig));
    }
    obj.insert("duration_ms".into(), json!(duration_ms));
    obj.insert("text".into(), json!(text));
    if text.is_empty() || ending == WorkerState::Failed {
        if let Some(tail) = diagnostic.filter(|t| !t.trim().is_empty()) {
            obj.insert("diagnostic_tail".into(), json!(tail));
        }
    }
    if let Some(bot) = &worker.caller_bot_id {
        obj.insert("caller_bot_id".into(), json!(bot));
    }
    if !woke.is_empty() {
        obj.insert("woke".into(), json!(woke));
    }
    if let Some(policy) = notify_policy {
        obj.insert("notify_policy".into(), json!(policy));
    }
    if let Some(reason) = notify_suppressed {
        obj.insert("notify_suppressed".into(), json!(reason));
    }
    Value::Object(obj).to_string()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn worker_blocked_json(
    worker: &Worker,
    state: &str,
    turn: u64,
    activity: Option<&str>,
    diagnostic: Option<&str>,
    woke: &[String],
    notify_policy: Option<&str>,
    notify_suppressed: Option<&str>,
) -> String {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_blocked"));
    obj.insert("worker_id".into(), json!(worker.id));
    obj.insert("state".into(), json!(state));
    obj.insert("turn".into(), json!(turn));
    if let Some(act) = activity.map(str::trim).filter(|s| !s.is_empty()) {
        obj.insert("activity".into(), json!(act));
    }
    if let Some(tail) = diagnostic.filter(|t| !t.trim().is_empty()) {
        obj.insert("diagnostic_tail".into(), json!(tail));
    }
    if let Some(bot) = &worker.caller_bot_id {
        obj.insert("caller_bot_id".into(), json!(bot));
    }
    if !woke.is_empty() {
        obj.insert("woke".into(), json!(woke));
    }
    if let Some(policy) = notify_policy {
        obj.insert("notify_policy".into(), json!(policy));
    }
    if let Some(reason) = notify_suppressed {
        obj.insert("notify_suppressed".into(), json!(reason));
    }
    Value::Object(obj).to_string()
}

pub(crate) fn append_worker_input_tx(
    tx: &Transaction<'_>,
    worker: &Worker,
    author: &str,
    action: &str,
    detail: Value,
    before_state: &str,
    reason: &str,
) -> Result<u64> {
    let mut obj = Map::new();
    obj.insert("type".into(), json!("worker_input"));
    obj.insert("worker_id".into(), json!(worker.id));
    obj.insert("action".into(), json!(action));
    if !detail.is_null() {
        obj.insert("detail".into(), detail);
    }
    if !before_state.trim().is_empty() {
        obj.insert("before_state".into(), json!(before_state.trim()));
    }
    if !reason.trim().is_empty() {
        obj.insert("reason".into(), json!(reason.trim()));
    }
    Ok(append_tx(
        tx,
        Stream::Task,
        &worker.task_id,
        AppendRequest {
            author,
            content: &Value::Object(obj).to_string(),
            idempotency_key: "",
            allow_runtime_author: false,
        },
    )?
    .record
    .seq)
}

/// Inject the exact list of Bots woken by a Task comment into its JSON payload.
pub(crate) fn with_woke_recipients(content: &str, woke: &[String]) -> String {
    if woke.is_empty() {
        return content.to_owned();
    }
    let Ok(mut value) = serde_json::from_str::<Value>(content) else {
        return content.to_owned();
    };
    if let Some(obj) = value.as_object_mut() {
        obj.insert("woke".into(), json!(woke));
        return value.to_string();
    }
    content.to_owned()
}

#[cfg(test)]
mod tests {
    use crate::core::{AppendRequest, TaskStatus, WorkerState, OWNER_AUTHOR};
    use crate::store::workers::WorkerSpawn;
    use crate::store::Store;
    use serde_json::{json, Value};

    fn records_json(store: &Store, task_id: &str) -> Vec<(String, Value)> {
        store
            .read_task(task_id, 0, None)
            .unwrap()
            .into_iter()
            .map(|r| {
                (
                    r.author,
                    serde_json::from_str::<Value>(r.content.get()).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn durable_causal_task_events_record_who_did_what_and_who_was_woken() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let lead = store.create_bot("lead", &["pi".into()]).unwrap();
        let qa = store.create_bot("qa", &["pi".into()]).unwrap();
        let project = store
            .create_project("Ops", &[lead.id.clone(), qa.id.clone()])
            .unwrap();

        let task = store
            .create_task_with_author(
                &project.id,
                "Ship timeline",
                "Keep full causal trail",
                &["audit".into()],
                std::slice::from_ref(&lead.id),
                OWNER_AUTHOR,
            )
            .unwrap();

        // Real update records diffs; no-op update appends nothing.
        store
            .update_task(
                &task.id,
                Some("Ship causal timeline"),
                None,
                &[],
                &[],
                std::slice::from_ref(&qa.id),
                &[],
                &lead.id,
            )
            .unwrap();
        let count_after_update = records_json(&store, &task.id).len();
        store
            .update_task(
                &task.id,
                Some("Ship causal timeline"),
                None,
                &[],
                &[],
                std::slice::from_ref(&qa.id),
                &[],
                &lead.id,
            )
            .unwrap();
        assert_eq!(records_json(&store, &task.id).len(), count_after_update);

        // Comment atomically records exact woke list matching bot_inbox.
        store
            .append_task_comment(
                &task.id,
                AppendRequest {
                    author: OWNER_AUTHOR,
                    content: &json!({"text": "Please audit"}).to_string(),
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
                &[lead.id.clone(), qa.id.clone()],
            )
            .unwrap();

        // Spawn -> start (idempotent) -> settle Done with notify=on_failure (quiet).
        let w1 = store
            .spawn_worker_with_meta(
                &WorkerSpawn {
                    task: task.id.clone(),
                    command: vec!["trae".into(), "run".into(), "{prompt}".into()],
                    cwd: "/tmp".into(),
                    prompt: "check".into(),
                    caller_project_id: Some(project.id.clone()),
                    caller_task_id: None,
                    caller_bot_id: Some(lead.id.clone()),
                    idempotency_key: "w1".into(),
                },
                Some("on_failure"),
                Some((7, 2)),
            )
            .unwrap();
        assert!(store.claim_worker_launch(&w1.id).unwrap());
        store
            .set_worker_running(&w1.id, Some("hc://1"), Some(1), 1000)
            .unwrap();
        store
            .settle_worker(&w1.id, WorkerState::Done, Some(0), None, None)
            .unwrap();

        // Second Worker stopped by owner and settled Failed -> wakes lead.
        let w2 = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["claude".into()],
                cwd: "/tmp".into(),
                prompt: "fix".into(),
                caller_project_id: Some(project.id.clone()),
                caller_task_id: None,
                caller_bot_id: Some(lead.id.clone()),
                idempotency_key: "w2".into(),
            })
            .unwrap();
        store
            .stop_worker_as(&w2.id, "superseded", OWNER_AUTHOR)
            .unwrap();
        store
            .settle_worker(&w2.id, WorkerState::Canceled, None, Some(15), None)
            .unwrap();

        // Third active Worker auto-stopped on Task delivery.
        let w3 = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["pi".into()],
                cwd: "/tmp".into(),
                prompt: "extra".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "w3".into(),
            })
            .unwrap();
        store
            .transition_task(&task.id, TaskStatus::Delivered, "all done", &lead.id, "")
            .unwrap();

        let recs = records_json(&store, &task.id);
        assert_eq!(recs[0].1["type"], "task_created");
        assert_eq!(recs[0].1["assignees"], json!([lead.id]));
        assert_eq!(recs[1].1["type"], "task_updated");
        assert_eq!(recs[1].0, lead.id);
        assert_eq!(recs[1].1["assigned"], json!([qa.id]));
        assert_eq!(recs[2].1["woke"], json!([lead.id, qa.id]));

        let w1_spawn = recs
            .iter()
            .find(|(_, v)| v["type"] == "worker_spawn" && v["worker_id"] == w1.id)
            .unwrap();
        assert_eq!(w1_spawn.1["wake_seq"], 7);
        assert_eq!(w1_spawn.1["wake_occurrence"], 2);

        let w1_started = recs
            .iter()
            .filter(|(_, v)| v["type"] == "worker_started" && v["worker_id"] == w1.id)
            .count();
        assert_eq!(w1_started, 1);

        let w1_done = recs
            .iter()
            .find(|(_, v)| v["type"] == "worker_done" && v["worker_id"] == w1.id)
            .unwrap();
        assert_eq!(w1_done.1["ending"], "done");
        assert_eq!(w1_done.1["notify_suppressed"], "on_failure");
        assert!(w1_done.1.get("woke").is_none());

        let w2_stop = recs
            .iter()
            .find(|(_, v)| v["type"] == "worker_stop_requested" && v["worker_id"] == w2.id)
            .unwrap();
        assert_eq!(w2_stop.0, OWNER_AUTHOR);
        assert_eq!(w2_stop.1["reason"], "superseded");

        let w2_done = recs
            .iter()
            .find(|(_, v)| v["type"] == "worker_done" && v["worker_id"] == w2.id)
            .unwrap();
        assert_eq!(w2_done.1["ending"], "canceled");
        assert_eq!(w2_done.1["woke"], json!([lead.id]));

        let delivered = recs
            .iter()
            .find(|(_, v)| v["type"] == "task_status" && v["to"] == "delivered")
            .unwrap();
        assert_eq!(delivered.1["from"], "in_progress");
        assert_eq!(delivered.1["stopped_workers"], json!([w3.id]));
    }

    #[test]
    fn repeated_stop_is_idempotent_and_records_one_stop_event() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let project = store.create_project("Ops", &[]).unwrap();
        let task = store.create_task(&project.id, "Ship", "goal", &[]).unwrap();
        let worker = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["pi".into()],
                cwd: "/tmp".into(),
                prompt: "fix".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "w1".into(),
            })
            .unwrap();

        store.stop_worker(&worker.id, "first").unwrap();
        // A double-click or CLI retry must not append a second audit event.
        store.stop_worker(&worker.id, "second").unwrap();

        let stop_events = records_json(&store, &task.id)
            .into_iter()
            .filter(|(_, content)| content["type"] == "worker_stop_requested")
            .collect::<Vec<_>>();
        assert_eq!(stop_events.len(), 1);
        assert_eq!(stop_events[0].1["reason"], "first");
        assert!(
            store
                .get_worker(&worker.id)
                .unwrap()
                .unwrap()
                .stop_requested
        );

        // Stop after settlement remains idempotent for an already-flagged Worker.
        store
            .settle_worker(&worker.id, WorkerState::Canceled, None, Some(1), None)
            .unwrap();
        store.stop_worker(&worker.id, "late").unwrap();

        // A naturally settled Worker that was never stop-requested still refuses.
        let finished = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["pi".into()],
                cwd: "/tmp".into(),
                prompt: "other".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "w2".into(),
            })
            .unwrap();
        store
            .settle_worker(&finished.id, WorkerState::Done, Some(0), None, None)
            .unwrap();
        assert!(store.stop_worker(&finished.id, "late").is_err());
    }

    #[test]
    fn inline_prompt_worker_can_report_while_launch_reply_is_pending() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        store.allow_all_worker_commands_for_tests();
        let bot = store.create_bot("Lead", &["pi".into()]).unwrap();
        let project = store
            .create_project("Ops", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store.create_task(&project.id, "Check", "", &[]).unwrap();

        let inline = store
            .spawn_worker(&WorkerSpawn {
                task: task.id.clone(),
                command: vec!["fake-cli".into(), "{prompt}".into()],
                cwd: dir.path().display().to_string(),
                prompt: "check".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "inline-early-report".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&inline.id).unwrap());
        store
            .report_worker(&inline.id, "completed early", "early-report")
            .unwrap();
        assert!(store
            .get_worker(&inline.id)
            .unwrap()
            .unwrap()
            .result_seq
            .is_some());
        store
            .set_worker_running(&inline.id, Some("hc://inline"), Some(1), 1_000)
            .unwrap();

        let interactive = store
            .spawn_worker(&WorkerSpawn {
                task: task.id,
                command: vec!["pi".into()],
                cwd: dir.path().display().to_string(),
                prompt: "check".into(),
                caller_project_id: None,
                caller_task_id: None,
                caller_bot_id: None,
                idempotency_key: "interactive-report".into(),
            })
            .unwrap();
        assert!(store.claim_worker_launch(&interactive.id).unwrap());
        assert!(store
            .report_worker(&interactive.id, "too early", "early-report")
            .is_err());
    }
}
