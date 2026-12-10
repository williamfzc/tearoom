//! The one "Needs you" read projection (owned decision: docs/product.md,
//! "Desktop workspace"): why a Project or Task needs its owner right now.
//! A pure view over caller-supplied rows plus one panel-state lookup; it
//! reads nothing itself, and the CLI and desktop faces are its only callers.

use crate::core::{Task, Worker, WorkerState};
use crate::store::knocks::BotMailbox;
use serde_json::{json, Value};

/// Why a Task needs its owner: the Task's open asks, a live `blocked` or
/// `error` terminal on each active Worker, and each `unconfirmed`/`lost`
/// run without a recorded stop request. `panel_state` maps a panel name to its
/// observed `hc` state; an unobserved panel raises nothing — no Needs you
/// derived from silence (docs/domain/open-questions.md).
pub fn task_reasons<'a>(
    asks: &[Value],
    workers: &[Worker],
    panel_state: impl Fn(&str) -> Option<&'a str>,
) -> Vec<Value> {
    let mut reasons: Vec<Value> = asks.iter().map(ask_reason).collect();
    for worker in workers {
        if !worker.stop_requested
            && matches!(worker.state, WorkerState::Unconfirmed | WorkerState::Lost)
        {
            reasons.push(json!({
                "reason": "attention",
                "worker": worker.id,
                "task": worker.task_id,
                "state": worker.state.as_str(),
            }));
        } else if worker.state.active() {
            if let Some(state) = panel_state(&worker.panel).filter(|s| is_live_block(s)) {
                reasons.push(json!({"reason":"blocked","worker":worker.id,"state":state}));
            }
        }
    }
    reasons
}

/// Why a Project needs its owner: the Project's open asks; per member Bot the
/// non-empty mailbox `attention` text (exhausted knock budget) and a live
/// `blocked`/`error` terminal; then every Task reason of its Tasks, over the
/// Workers bound to them. `bot_panels` carries each member Bot's id beside its
/// `hc` panel name; a Bot whose panel cannot be named is unobservable.
pub fn project_reasons<'a>(
    asks: &[Value],
    bot_panels: &[(String, String)],
    mailboxes: &[BotMailbox],
    tasks: &[Task],
    workers: &[Worker],
    panel_state: impl Fn(&str) -> Option<&'a str>,
) -> Vec<Value> {
    let mut reasons: Vec<Value> = asks.iter().map(ask_reason).collect();
    for (bot, panel) in bot_panels {
        if let Some(mailbox) = mailboxes.iter().find(|row| &row.bot_id == bot) {
            if !mailbox.attention.is_empty() {
                reasons.push(json!({"reason":"attention","bot":bot,"text":mailbox.attention}));
            }
        }
        if let Some(state) = panel_state(panel).filter(|s| is_live_block(s)) {
            reasons.push(json!({"reason":"blocked","bot":bot,"state":state}));
        }
    }
    let owned = workers
        .iter()
        .filter(|worker| tasks.iter().any(|task| task.id == worker.task_id))
        .cloned()
        .collect::<Vec<_>>();
    reasons.extend(task_reasons(&[], &owned, &panel_state));
    reasons
}

/// The ask reason object: one open `--to @owner` ask, cleared by an owner reply.
fn ask_reason(ask: &Value) -> Value {
    json!({"reason":"ask","seq":ask["seq"],"text":ask["text"]})
}

/// Only an observed `blocked` or `error` terminal needs the owner; silence,
/// `unknown`, or a missing panel raises nothing.
fn is_live_block(state: &str) -> bool {
    state == "blocked" || state == "error"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::TaskStatus;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn worker(id: &str, task: &str, state: WorkerState) -> Worker {
        Worker {
            id: id.into(),
            task_id: task.into(),
            caller_project_id: None,
            caller_task_id: None,
            caller_bot_id: None,
            command: vec!["/bin/true".into()],
            cwd: String::new(),
            panel: format!("panel-{id}"),
            hc_address: None,
            baseline_turn: None,
            state,
            stop_requested: false,
            prompt_seq: 0,
            result_seq: None,
            diagnostic_tail: None,
            exit_code: None,
            signal: None,
            error: String::new(),
            created: String::new(),
            started_ms: None,
            finished_ms: None,
            cleaned_up: false,
        }
    }

    fn mailbox(bot: &str, attention: &str) -> BotMailbox {
        BotMailbox {
            project_id: "p".into(),
            bot_id: bot.into(),
            panel: format!("panel-{bot}"),
            in_flight: false,
            last_knock_seq: 0,
            launch_fails: 0,
            knock_retries: 0,
            next_retry_ms: 0,
            attention: attention.into(),
            unread: 0,
            latest: 0,
            active: false,
            member: true,
        }
    }

    fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            number: 1,
            project_id: "p".into(),
            title: "T".into(),
            description: String::new(),
            status: TaskStatus::InProgress,
            status_note: String::new(),
            waiting_wake_seq: None,
            tags: vec![],
            assignees: vec![],
            created: String::new(),
            updated: String::new(),
        }
    }

    fn states(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(panel, state)| (panel.to_string(), state.to_string()))
            .collect()
    }

    /// Listing semantics: no panel is ever observed.
    fn nothing(_: &str) -> Option<&'static str> {
        None
    }

    #[test]
    fn an_open_ask_needs_an_answer() {
        let asks =
            [json!({"seq": 3, "author": "b1", "text": "Choose scope", "options": ["Small"]})];
        assert_eq!(
            task_reasons(&asks, &[], nothing),
            vec![json!({"reason":"ask","seq":3,"text":"Choose scope"})]
        );
    }

    #[test]
    fn a_blocked_active_worker_needs_unblocking() {
        let workers = [worker("w1", "t1", WorkerState::Running)];
        let blocked = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            task_reasons(&[], &workers, |panel: &str| blocked
                .get(panel)
                .map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
        let error = states(&[("panel-w1", "error")]);
        assert_eq!(
            task_reasons(&[], &workers, |panel: &str| error
                .get(panel)
                .map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"error"})]
        );
    }

    #[test]
    fn lost_and_unconfirmed_workers_need_review() {
        let mut stopped = worker("w3", "t1", WorkerState::Unconfirmed);
        stopped.stop_requested = true;
        let workers = [
            worker("w1", "t1", WorkerState::Lost),
            worker("w2", "t1", WorkerState::Unconfirmed),
            stopped,
        ];
        assert_eq!(
            task_reasons(&[], &workers, nothing),
            vec![
                json!({"reason":"attention","worker":"w1","task":"t1","state":"lost"}),
                json!({"reason":"attention","worker":"w2","task":"t1","state":"unconfirmed"}),
            ]
        );
    }

    #[test]
    fn a_settled_worker_needs_nothing() {
        let workers = [
            worker("w1", "t1", WorkerState::Done),
            worker("w2", "t1", WorkerState::Failed),
        ];
        let live = states(&[("panel-w1", "blocked"), ("panel-w2", "error")]);
        assert!(task_reasons(&[], &workers, |panel: &str| live
            .get(panel)
            .map(String::as_str))
        .is_empty());
    }

    #[test]
    fn an_unknown_or_unobserved_panel_derives_nothing() {
        let workers = [worker("w1", "t1", WorkerState::Running)];
        let unknown = states(&[("panel-w1", "unknown")]);
        assert!(task_reasons(&[], &workers, |panel: &str| unknown
            .get(panel)
            .map(String::as_str))
        .is_empty());
        assert!(task_reasons(&[], &workers, nothing).is_empty());
    }

    #[test]
    fn a_bot_with_mailbox_attention_needs_attention() {
        let bots = [("b1".to_string(), "panel-b1".to_string())];
        let mailboxes = [mailbox("b1", "inbox past retry budget"), mailbox("b2", "")];
        let project = project_reasons(&[], &bots, &mailboxes, &[], &[], nothing);
        assert_eq!(
            project,
            vec![json!({"reason":"attention","bot":"b1","text":"inbox past retry budget"})]
        );
    }

    #[test]
    fn the_project_view_aggregates_asks_bots_and_task_reasons() {
        let asks = [json!({"seq": 3, "author": "b1", "text": "Choose scope"})];
        let bots = [("b1".to_string(), "panel-b1".to_string())];
        let mailboxes = [mailbox("b1", "3 unacknowledged items")];
        let tasks = [task("t1")];
        let workers = [
            worker("w1", "t1", WorkerState::Running),
            worker("w2", "elsewhere", WorkerState::Lost),
        ];
        let live = states(&[("panel-b1", "blocked"), ("panel-w1", "working")]);
        assert_eq!(
            project_reasons(&asks, &bots, &mailboxes, &tasks, &workers, |panel: &str| {
                live.get(panel).map(String::as_str)
            }),
            vec![
                json!({"reason":"ask","seq":3,"text":"Choose scope"}),
                json!({"reason":"attention","bot":"b1","text":"3 unacknowledged items"}),
                json!({"reason":"blocked","bot":"b1","state":"blocked"}),
            ]
        );
        let worker_blocked = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            project_reasons(&[], &bots, &[], &tasks, &workers, |panel: &str| {
                worker_blocked.get(panel).map(String::as_str)
            }),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
    }
}
