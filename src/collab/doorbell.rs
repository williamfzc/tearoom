//! Doorbell prompt formatting for Project sessions and isolated Task side-threads.
use crate::store::{
    inbox::InboxItem, knocks::BotMailbox, task_knocks::TaskBotMailbox, task_mail::TaskInboxItem,
};
use std::collections::BTreeMap;

/// Reminder appended to doorbell hooks: Worker admission is policy-owned.
const WORKER_POLICY_HINT: &str =
    "Check \"$TEAROOM_CLI\" worker policy show for allowed Agents and models before spawning a Worker; never bypass that policy.";

/// Optional prompt injected when the owner enables Worktree preference in Settings.
const WORKTREE_PROMPT_HINT: &str =
    "Worktree preference is enabled: for Git repository Tasks, create a dedicated git worktree and branch for the Task first, then bind it with \"$TEAROOM_CLI\" task update --task <task> --workspace <worktree-path> so all work and Workers on that Task share it.\n";

pub(super) fn format_kind_counts<'a>(kinds: impl IntoIterator<Item = &'a str>) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for kind in kinds {
        *counts.entry(kind).or_default() += 1;
    }
    let label = |kind: &str, count: usize| match (kind, count) {
        ("message", 1) => "1 message".to_owned(),
        ("message", _) => format!("{count} messages"),
        ("wake", 1) => "1 wake".to_owned(),
        ("wake", _) => format!("{count} wakes"),
        _ => format!("{count} {kind}"),
    };
    let mut parts: Vec<String> = ["message", "worker_done", "wake"]
        .into_iter()
        .filter_map(|k| counts.remove(k).map(|n| label(k, n)))
        .collect();
    parts.extend(counts.into_iter().map(|(k, n)| label(k, n)));
    parts.join(", ")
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
        "[TEAROOM HOOK] {} unread {word} in this Project{tail}\n{startup}{handoff}\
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

pub(crate) fn task_doorbell(
    m: &TaskBotMailbox,
    items: &[TaskInboxItem],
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
        "Session start: read SOUL.md before acting. You are in an isolated Task side-thread for this Task only; never mix in unrelated Tasks or Direct Chat. Treat Task Records after your latest `session_reset` for this Bot as the active conversation; older history is reference only.\n"
    } else {
        ""
    };
    let handoff = if items
        .iter()
        .any(|item| item.source_key.starts_with("task_assignment:"))
    {
        "For this Task handoff, check that the Task is still open and assigned to you. Begin the work or delegate to a Worker before acknowledging it.\n"
    } else {
        ""
    };
    let (t, n, b) = (&m.task_id, m.task_number, &m.bot_id);
    let worktree = if worktree_prompt {
        format!(
            "Worktree preference is enabled: for Git repository Tasks, create a dedicated git worktree and branch for Task #{n} first, then bind it with \"$TEAROOM_CLI\" task update --task {t} --workspace <worktree-path> so all work and Workers on this Task share it.\n"
        )
    } else {
        String::new()
    };
    format!(
        "[TEAROOM HOOK] {} unread {word} in Task #{n} side-thread{tail}\n{startup}{handoff}\
Read inbox: \"$TEAROOM_CLI\" task inbox --task {t} --bot {b}\n\
Read task history: \"$TEAROOM_CLI\" task read --task {t}\n\
Reply on this Task via \"$TEAROOM_CLI\" task note --task {t} --text \"...\"; terminal output is not delivered. Never mix in unrelated Tasks.\n\
If this request carries research, fix, implementation, or other progress intent, start it yourself or delegate to a Worker. Leave this Task in To do only when the owner explicitly asks to record it for later or defer it.\n\
{policy}\n\
{worktree}\
After handling the work and recording any Task progress or result, acknowledge the highest contiguous handled inbox_seq, then end your turn:\n\
\"$TEAROOM_CLI\" task inbox ack --task {t} --bot {b} --up-to INBOX_SEQ",
        m.unread,
        policy = WORKER_POLICY_HINT,
    )
}
