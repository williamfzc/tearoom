//! Doorbell prompt formatting for unified Bot Project sessions.
use crate::store::{inbox::InboxItem, knocks::BotMailbox};
use std::collections::BTreeMap;

/// Reminder appended to doorbell hooks: Worker admission is policy-owned.
const WORKER_POLICY_HINT: &str =
    "Check \"$TEAROOM_CLI\" worker policy show for allowed Agents and models before spawning a Worker; never bypass that policy.";

/// Optional prompt injected when the owner enables Worktree preference in Settings.
const WORKTREE_PROMPT_HINT: &str =
    "Worktree preference is enabled: for Git repository Tasks, create a dedicated git worktree and branch for the Task first, then bind it with \"$TEAROOM_CLI\" task update --task <task> --workspace <worktree-path> so all work and Workers on that Task share it.\n";

/// Task routing and delegation guidance injected whenever Task items appear in a Bot's inbox.
const TASK_ROUTING_HINT: &str =
    "Task items are in this inbox: inspect each referenced Task with \"$TEAROOM_CLI\" task show/read --task <task> and reply on that Task via \"$TEAROOM_CLI\" task note --task <task> --text \"...\" (never mix Task replies into Direct Chat).\n\
     For rework on an existing Task, record new requirements back on that Task's comments (reopen it if closed) instead of opening duplicate Tasks, and prefer delegating heavier coding or research work to a Worker (\"$TEAROOM_CLI\" worker spawn --task <task> ...) in the Task's workspace to keep this warm session light.\n";

/// Guidance injected when one or more Workers are blocked/errored on a terminal prompt.
const WORKER_BLOCKED_HINT: &str =
    "Blocked Worker(s) need attention: inspect screen output with \"$TEAROOM_CLI\" worker read --worker <worker>, then unblock with \"$TEAROOM_CLI\" worker input --worker <worker> (--text \"...\" | --key <key>... | --interrupt), stop with \"$TEAROOM_CLI\" worker stop --worker <worker>, or escalate to @owner on the Task if human login or high-risk approval is required.\n";

pub(super) fn format_kind_counts<'a>(kinds: impl IntoIterator<Item = &'a str>) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    let label = |kind: &str, count: usize| match (kind, count) {
        ("message", 1) => "1 message".to_owned(),
        ("message", _) => format!("{count} messages"),
        ("worker_blocked", 1) => "1 blocked worker".to_owned(),
        ("worker_blocked", _) => format!("{count} blocked workers"),
        ("wake", 1) => "1 wake".to_owned(),
        ("wake", _) => format!("{count} wakes"),
        _ => format!("{count} {kind}"),
    };
    let mut parts: Vec<String> = ["message", "worker_done", "worker_blocked", "wake"]
        .into_iter()
        .filter_map(|k| counts.remove(k).map(|n| label(k, n)))
        .collect();
    parts.extend(counts.into_iter().map(|(k, n)| label(k, n)));
    parts.join(", ")
}

fn has_task_items(items: &[InboxItem]) -> bool {
    items.iter().any(|item| {
        item.kind == "worker_blocked"
            || item.ref_id.starts_with("task:")
            || item.source_key.starts_with("task_")
            || item.source_key.starts_with("worker:")
            || item.source_key.starts_with("worker_blocked:")
            || item.summary.starts_with("Task #")
    })
}

pub(super) fn project_doorbell(
    m: &BotMailbox,
    items: &[InboxItem],
    first: bool,
    worktree_prompt: bool,
) -> String {
    let word = if m.unread == 1 { "item" } else { "items" };
    let summary = format_kind_counts(items.iter().map(|i| i.kind.as_str()));
    let tail = if summary.is_empty() {
        String::new()
    } else {
        format!(" ({summary})")
    };
    let startup = if first {
        "Session start: read SOUL.md before acting. Treat Records after your latest `session_reset` for this Bot as the active conversation; older history is reference only. Resume from open Tasks and their activity. Check relevant Project messages and current Worker and Wake state before acting.\n"
    } else {
        ""
    };
    let task_guidance = if has_task_items(items) {
        TASK_ROUTING_HINT
    } else {
        ""
    };
    let blocked_guidance = if items.iter().any(|item| item.kind == "worker_blocked") {
        WORKER_BLOCKED_HINT
    } else {
        ""
    };
    let handoff = if items
        .iter()
        .any(|item| item.source_key.starts_with("task_assignment:"))
    {
        "For each Task handoff, check that the Task is still open and assigned to you. Begin the work or delegate to a Worker before acknowledging it.\n"
    } else {
        ""
    };
    let (p, b) = (&m.project_id, &m.bot_id);
    let worktree = if worktree_prompt {
        WORKTREE_PROMPT_HINT
    } else {
        ""
    };
    format!(
        "[TEAROOM HOOK] {} unread {word} in this Project{tail}\n{startup}{task_guidance}{blocked_guidance}{handoff}\
Read inbox: \"$TEAROOM_CLI\" project inbox --project {p} --bot {b}\n\
Read referenced records as needed. Reply via CLI; terminal output is not delivered.\n\
If a request carries research, fix, implementation, or other progress intent, create or take the Task, then start it yourself or delegate to a Worker. Leave a Task in To do only when the request explicitly asks to record it for later or defer it.\n\
{policy}\n\
{worktree}\
After handling the work and recording any Task progress or result, acknowledge the highest contiguous handled inbox_seq, then end your turn:\n\
\"$TEAROOM_CLI\" project inbox ack --project {p} --bot {b} --up-to INBOX_SEQ",
        m.unread,
        policy = WORKER_POLICY_HINT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doorbell_surfaces_blocked_worker_count_and_unblock_commands() {
        let m = BotMailbox {
            project_id: "p-1".into(),
            bot_id: "b-1".into(),
            panel: "tr-p-1-b-1".into(),
            in_flight: false,
            last_knock_seq: 0,
            launch_fails: 0,
            knock_retries: 0,
            next_retry_ms: 0,
            attention: String::new(),
            unread: 1,
            latest: 1,
            active: true,
            member: true,
        };
        let items = [InboxItem {
            project_id: "p-1".into(),
            bot_id: "b-1".into(),
            inbox_seq: 1,
            source_key: "worker_blocked:w-1:1:blocked".into(),
            kind: "worker_blocked".into(),
            ref_id: "w-1".into(),
            summary: "Worker w-1 blocked: Trust this folder?".into(),
            created: "2026-12-10T00:00:00Z".into(),
            acked_at: None,
        }];
        let text = project_doorbell(&m, &items, false, false);
        assert!(text.contains("(1 blocked worker)"));
        assert!(text.contains("worker read --worker <worker>"));
        assert!(text.contains("worker input --worker <worker>"));
    }
}
