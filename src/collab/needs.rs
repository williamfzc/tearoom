//! The one "Needs you" read projection (owned decision: docs/product.md,
//! "Desktop workspace"): why a Project or Task needs its owner right now.
//! A pure view over caller-supplied rows plus one panel-state lookup; it
//! reads nothing itself, and the CLI and desktop faces are its only callers.

use crate::core::{Task, Worker};
use crate::store::knocks::BotMailbox;
use crate::store::task_knocks::TaskBotMailbox;
use crate::store::workers::WorkerBlockState;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Grace window before an unresolved Bot-managed Worker `blocked`/`error`
/// escalates to Owner `Needs you`.
pub const BOT_BLOCK_GRACE_MS: i64 = 45_000;

/// Settle buffer after a Bot sends `worker_input` so a normal
/// `Enter` -> `working` transition never flickers `Needs you`.
pub const BOT_INPUT_SETTLE_MS: i64 = 5_000;

/// Task side-thread panels `(task_id, bot_id, panel)`, durable mailbox rows,
/// and optional Bot-managed Worker block grace-window context for the
/// `Needs you` projection.
#[derive(Clone, Copy, Default)]
pub struct TaskThreads<'a> {
    pub panels: &'a [(String, String, String)],
    pub mailboxes: &'a [TaskBotMailbox],
    pub worker_blocks: Option<&'a BTreeMap<String, WorkerBlockState>>,
    pub now_ms: i64,
}

impl<'a> TaskThreads<'a> {
    /// Attach Bot-managed Worker block grace context at `now_ms`.
    pub fn with_worker_blocks(
        worker_blocks: &'a BTreeMap<String, WorkerBlockState>,
        now_ms: i64,
    ) -> Self {
        Self {
            panels: &[],
            mailboxes: &[],
            worker_blocks: Some(worker_blocks),
            now_ms,
        }
    }
}

/// Whether an active Worker whose live terminal is `blocked` or `error`
/// should escalate to Owner `Needs you` at `now_ms`.
pub fn bot_block_escalated(
    worker: &Worker,
    block_states: Option<&BTreeMap<String, WorkerBlockState>>,
    now_ms: i64,
) -> bool {
    if worker.caller_bot_id.is_none() {
        return true;
    }
    let Some(meta) = block_states.and_then(|map| map.get(&worker.id)) else {
        return true;
    };
    if !meta.bot_handling {
        return true;
    }
    let (Some(blocked_seq), Some(blocked_ms)) = (meta.latest_blocked_seq, meta.latest_blocked_ms)
    else {
        return false;
    };
    if let (Some(input_seq), Some(input_ms)) = (meta.latest_bot_input_seq, meta.latest_bot_input_ms)
    {
        if input_seq > blocked_seq {
            return now_ms.saturating_sub(input_ms) >= BOT_INPUT_SETTLE_MS;
        }
    }
    now_ms.saturating_sub(blocked_ms) >= BOT_BLOCK_GRACE_MS
}

/// Why a Task needs its owner: the Task's open asks, a live `blocked` or
/// `error` terminal on each active Worker or `(Task, Bot)` side-thread, and
/// each open Task side-thread mailbox with non-empty `attention` text. `panel_state`
/// maps a panel name to its observed `hc` state; an unobserved panel raises
/// nothing — no Needs you derived from silence (docs/domain/open-questions.md).
pub fn task_reasons<'a>(
    asks: &[Value],
    workers: &[Worker],
    threads: TaskThreads<'_>,
    panel_state: impl Fn(&str) -> Option<&'a str>,
) -> Vec<Value> {
    let mut reasons: Vec<Value> = asks.iter().map(ask_reason).collect();
    for worker in workers {
        if worker.state.active() {
            if let Some(state) = panel_state(&worker.panel).filter(|s| is_live_block(s)) {
                if bot_block_escalated(worker, threads.worker_blocks, threads.now_ms) {
                    reasons.push(json!({"reason":"blocked","worker":worker.id,"state":state}));
                }
            }
        }
    }
    for mailbox in threads.mailboxes {
        if mailbox.task_open && mailbox.bot_exists && !mailbox.attention.is_empty() {
            reasons.push(json!({
                "reason": "attention",
                "bot": mailbox.bot_id,
                "task": mailbox.task_id,
                "text": mailbox.attention,
            }));
        }
    }
    for (task_id, bot_id, panel) in threads.panels {
        if let Some(state) = panel_state(panel).filter(|s| is_live_block(s)) {
            reasons.push(json!({
                "reason": "blocked",
                "bot": bot_id,
                "task": task_id,
                "state": state,
            }));
        }
    }
    reasons
}

/// Why a Project needs its owner: the Project's open asks; per member Bot the
/// non-empty mailbox `attention` text (exhausted knock budget) and a live
/// `blocked`/`error` terminal; then every Task reason of its Tasks, over the
/// Workers and `(Task, Bot)` side-threads bound to them. `bot_panels` carries
/// each member Bot's id beside its `hc` panel name; a Bot whose panel cannot
/// be named is unobservable.
pub fn project_reasons<'a>(
    asks: &[Value],
    bot_panels: &[(String, String)],
    mailboxes: &[BotMailbox],
    tasks: &[Task],
    workers: &[Worker],
    threads: TaskThreads<'_>,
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
    let has_task = |id: &str| tasks.iter().any(|task| task.id == id);
    let owned_workers = workers
        .iter()
        .filter(|worker| has_task(&worker.task_id))
        .cloned()
        .collect::<Vec<_>>();
    let owned_panels = threads
        .panels
        .iter()
        .filter(|(task_id, _, _)| has_task(task_id))
        .cloned()
        .collect::<Vec<_>>();
    let owned_mailboxes = threads
        .mailboxes
        .iter()
        .filter(|mailbox| has_task(&mailbox.task_id))
        .cloned()
        .collect::<Vec<_>>();
    reasons.extend(task_reasons(
        &[],
        &owned_workers,
        TaskThreads {
            panels: &owned_panels,
            mailboxes: &owned_mailboxes,
            worker_blocks: threads.worker_blocks,
            now_ms: threads.now_ms,
        },
        &panel_state,
    ));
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
    use crate::core::{TaskStatus, WorkerState};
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

    fn task_mailbox(task: &str, bot: &str, attention: &str, task_open: bool) -> TaskBotMailbox {
        TaskBotMailbox {
            task_id: task.into(),
            task_number: 1,
            project_id: "p".into(),
            bot_id: bot.into(),
            panel: format!("tr-t-{task}-{bot}"),
            in_flight: false,
            last_knock_seq: 0,
            launch_fails: 0,
            knock_retries: 0,
            next_retry_ms: 0,
            attention: attention.into(),
            unread: 1,
            latest: 1,
            active: true,
            task_open,
            bot_exists: true,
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
            workspace: None,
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
            task_reasons(&asks, &[], TaskThreads::default(), nothing),
            vec![json!({"reason":"ask","seq":3,"text":"Choose scope"})]
        );
    }

    #[test]
    fn a_blocked_active_worker_needs_unblocking() {
        let workers = [worker("w1", "t1", WorkerState::Running)];
        let blocked = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            task_reasons(&[], &workers, TaskThreads::default(), |panel: &str| {
                blocked.get(panel).map(String::as_str)
            }),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
        let error = states(&[("panel-w1", "error")]);
        assert_eq!(
            task_reasons(&[], &workers, TaskThreads::default(), |panel: &str| {
                error.get(panel).map(String::as_str)
            }),
            vec![json!({"reason":"blocked","worker":"w1","state":"error"})]
        );
    }

    #[test]
    fn historical_uncertain_workers_do_not_need_owner_attention() {
        let mut stopped = worker("w3", "t1", WorkerState::Unconfirmed);
        stopped.stop_requested = true;
        let workers = [
            worker("w1", "t1", WorkerState::Lost),
            worker("w2", "t1", WorkerState::Unconfirmed),
            stopped,
            worker("w4", "t1", WorkerState::Running),
            worker("w5", "t1", WorkerState::Done),
        ];
        let live = states(&[("panel-w1", "blocked"), ("panel-w2", "error")]);
        assert!(
            task_reasons(&[], &workers, TaskThreads::default(), |panel| live
                .get(panel)
                .map(String::as_str))
            .is_empty()
        );
        assert!(project_reasons(
            &[],
            &[],
            &[],
            &[task("t1")],
            &workers,
            TaskThreads::default(),
            |panel| live.get(panel).map(String::as_str)
        )
        .is_empty());
    }

    #[test]
    fn a_settled_worker_needs_nothing() {
        let workers = [
            worker("w1", "t1", WorkerState::Done),
            worker("w2", "t1", WorkerState::Failed),
        ];
        let live = states(&[("panel-w1", "blocked"), ("panel-w2", "error")]);
        assert!(
            task_reasons(&[], &workers, TaskThreads::default(), |panel: &str| {
                live.get(panel).map(String::as_str)
            })
            .is_empty()
        );
    }

    #[test]
    fn an_unknown_or_unobserved_panel_derives_nothing() {
        let workers = [worker("w1", "t1", WorkerState::Running)];
        let unknown = states(&[("panel-w1", "unknown")]);
        assert!(
            task_reasons(&[], &workers, TaskThreads::default(), |panel: &str| {
                unknown.get(panel).map(String::as_str)
            })
            .is_empty()
        );
        assert!(task_reasons(&[], &workers, TaskThreads::default(), nothing).is_empty());
    }

    #[test]
    fn a_bot_with_mailbox_attention_needs_attention() {
        let bots = [("b1".to_string(), "panel-b1".to_string())];
        let mailboxes = [mailbox("b1", "inbox past retry budget"), mailbox("b2", "")];
        let project = project_reasons(
            &[],
            &bots,
            &mailboxes,
            &[],
            &[],
            TaskThreads::default(),
            nothing,
        );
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
            project_reasons(
                &asks,
                &bots,
                &mailboxes,
                &tasks,
                &workers,
                TaskThreads::default(),
                |panel: &str| live.get(panel).map(String::as_str),
            ),
            vec![
                json!({"reason":"ask","seq":3,"text":"Choose scope"}),
                json!({"reason":"attention","bot":"b1","text":"3 unacknowledged items"}),
                json!({"reason":"blocked","bot":"b1","state":"blocked"}),
            ]
        );
        let worker_blocked = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            project_reasons(
                &[],
                &bots,
                &[],
                &tasks,
                &workers,
                TaskThreads::default(),
                |panel: &str| worker_blocked.get(panel).map(String::as_str),
            ),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
    }

    #[test]
    fn a_task_side_thread_with_attention_or_blocked_panel_needs_you() {
        let mailboxes = [
            task_mailbox("t1", "b1", "could not be woken", true),
            task_mailbox("t1", "b2", "closed task ignored", false),
            task_mailbox("t1", "b3", "", true),
        ];
        let panels = [
            ("t1".into(), "b1".into(), "tr-t-t1-b1".into()),
            ("t1".into(), "b3".into(), "tr-t-t1-b3".into()),
        ];
        let threads = TaskThreads {
            panels: &panels,
            mailboxes: &mailboxes,
            ..Default::default()
        };
        let live = states(&[("tr-t-t1-b1", "blocked"), ("tr-t-t1-b3", "error")]);
        assert_eq!(
            task_reasons(&[], &[], threads, |panel: &str| live
                .get(panel)
                .map(String::as_str)),
            vec![
                json!({"reason":"attention","bot":"b1","task":"t1","text":"could not be woken"}),
                json!({"reason":"blocked","bot":"b1","task":"t1","state":"blocked"}),
                json!({"reason":"blocked","bot":"b3","task":"t1","state":"error"}),
            ]
        );
        let idle = states(&[("tr-t-t1-b1", "idle"), ("tr-t-t1-b3", "unknown")]);
        assert_eq!(
            task_reasons(&[], &[], threads, |panel: &str| idle
                .get(panel)
                .map(String::as_str)),
            vec![json!({"reason":"attention","bot":"b1","task":"t1","text":"could not be woken"})]
        );
    }

    #[test]
    fn project_reasons_surfaces_task_side_thread_needs_only_for_its_tasks() {
        let tasks = [task("t1")];
        let mailboxes = [
            task_mailbox("t1", "b1", "knock budget exhausted", true),
            task_mailbox("other", "b2", "belongs elsewhere", true),
        ];
        let panels = [
            ("t1".into(), "b1".into(), "tr-t-t1-b1".into()),
            ("other".into(), "b2".into(), "tr-t-other-b2".into()),
        ];
        let threads = TaskThreads {
            panels: &panels,
            mailboxes: &mailboxes,
            ..Default::default()
        };
        let live = states(&[("tr-t-t1-b1", "blocked"), ("tr-t-other-b2", "error")]);
        assert_eq!(
            project_reasons(&[], &[], &[], &tasks, &[], threads, |panel: &str| live
                .get(panel)
                .map(String::as_str)),
            vec![
                json!({"reason":"attention","bot":"b1","task":"t1","text":"knock budget exhausted"}),
                json!({"reason":"blocked","bot":"b1","task":"t1","state":"blocked"}),
            ]
        );
    }

    fn bot_worker(id: &str, task: &str, bot: &str) -> Worker {
        let mut w = worker(id, task, WorkerState::Running);
        w.caller_bot_id = Some(bot.into());
        w
    }

    fn block_map(id: &str, state: WorkerBlockState) -> BTreeMap<String, WorkerBlockState> {
        let mut map = BTreeMap::new();
        map.insert(id.to_owned(), state);
        map
    }

    #[test]
    fn owner_spawned_worker_always_escalates_immediately() {
        let workers = [worker("w1", "t1", WorkerState::Running)];
        let blocks = BTreeMap::new();
        let threads = TaskThreads::with_worker_blocks(&blocks, 1_000);
        let live = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            task_reasons(&[], &workers, threads, |p| live.get(p).map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
    }

    #[test]
    fn bot_managed_worker_without_handling_bot_escalates_immediately() {
        let workers = [bot_worker("w1", "t1", "b1")];
        let blocks = block_map(
            "w1",
            WorkerBlockState {
                bot_handling: false,
                latest_blocked_seq: Some(2),
                latest_blocked_ms: Some(1_000),
                latest_bot_input_seq: None,
                latest_bot_input_ms: None,
            },
        );
        let threads = TaskThreads::with_worker_blocks(&blocks, 1_100);
        let live = states(&[("panel-w1", "blocked")]);
        assert_eq!(
            task_reasons(&[], &workers, threads, |p| live.get(p).map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
    }

    #[test]
    fn bot_managed_worker_respects_45s_grace_window() {
        let workers = [bot_worker("w1", "t1", "b1")];
        let live = states(&[("panel-w1", "blocked")]);

        // Missing worker_blocked record waits for the runtime to record it.
        let missing = block_map(
            "w1",
            WorkerBlockState {
                bot_handling: true,
                ..Default::default()
            },
        );
        assert!(task_reasons(
            &[],
            &workers,
            TaskThreads::with_worker_blocks(&missing, 100_000),
            |p| live.get(p).map(String::as_str),
        )
        .is_empty());

        // Within 45s grace window: suppressed from Owner Needs you.
        let blocks = block_map(
            "w1",
            WorkerBlockState {
                bot_handling: true,
                latest_blocked_seq: Some(5),
                latest_blocked_ms: Some(10_000),
                latest_bot_input_seq: None,
                latest_bot_input_ms: None,
            },
        );
        assert!(task_reasons(
            &[],
            &workers,
            TaskThreads::with_worker_blocks(&blocks, 10_000 + BOT_BLOCK_GRACE_MS - 1),
            |p| live.get(p).map(String::as_str),
        )
        .is_empty());

        // At >= 45s: escalates to Owner Needs you (both task and project views).
        let escalated = TaskThreads::with_worker_blocks(&blocks, 10_000 + BOT_BLOCK_GRACE_MS);
        assert_eq!(
            task_reasons(&[], &workers, escalated, |p| live
                .get(p)
                .map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
        assert_eq!(
            project_reasons(&[], &[], &[], &[task("t1")], &workers, escalated, |p| live
                .get(p)
                .map(String::as_str)),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );
    }

    #[test]
    fn bot_input_uses_5s_settle_buffer_then_escalates_before_45s() {
        let workers = [bot_worker("w1", "t1", "b1")];
        let live = states(&[("panel-w1", "blocked")]);
        let blocks = block_map(
            "w1",
            WorkerBlockState {
                bot_handling: true,
                latest_blocked_seq: Some(5),
                latest_blocked_ms: Some(10_000),
                latest_bot_input_seq: Some(6),
                latest_bot_input_ms: Some(12_000),
            },
        );

        // < 5s after Bot worker_input: do not flicker Needs you.
        assert!(task_reasons(
            &[],
            &workers,
            TaskThreads::with_worker_blocks(&blocks, 12_000 + BOT_INPUT_SETTLE_MS - 1),
            |p| live.get(p).map(String::as_str),
        )
        .is_empty());

        // >= 5s after Bot worker_input (still well before 45s): escalate immediately.
        assert_eq!(
            task_reasons(
                &[],
                &workers,
                TaskThreads::with_worker_blocks(&blocks, 12_000 + BOT_INPUT_SETTLE_MS),
                |p| live.get(p).map(String::as_str),
            ),
            vec![json!({"reason":"blocked","worker":"w1","state":"blocked"})]
        );

        // Older Bot input from a previous episode (seq < blocked_seq) does not
        // trigger fast escalation on the newer block episode.
        let stale_input = block_map(
            "w1",
            WorkerBlockState {
                bot_handling: true,
                latest_blocked_seq: Some(9),
                latest_blocked_ms: Some(10_000),
                latest_bot_input_seq: Some(6),
                latest_bot_input_ms: Some(5_000),
            },
        );
        assert!(task_reasons(
            &[],
            &workers,
            TaskThreads::with_worker_blocks(&stale_input, 20_000),
            |p| live.get(p).map(String::as_str),
        )
        .is_empty());
    }
}
