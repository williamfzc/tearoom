//! Interprets `herdr-core` (`hc`) terminal JSON into user-facing status and
//! cleaned live activity summaries, stripping Tearoom wake-up protocol noise.
use std::path::Path;

pub struct TerminalReport<'a> {
    pub state: Option<&'a str>,
    /// The program's activity summary with Tearoom's own wake-up protocol text
    /// removed; `None` when the report carries nothing user-facing.
    pub activity: Option<String>,
    pub kind: Option<&'a str>,
    pub progress: &'a serde_json::Value,
    pub reported: bool,
}

/// Distinctive lines of Tearoom's own doorbell prompt and protocol headers.
/// Agents may report the prompt verbatim or summarize it into a title such as
/// `Tearoom Hook Pro...`; neither is work progress the owner should see.
const INTERNAL_ACTIVITY_MARKERS: [&str; 15] = [
    "tearoom hook",
    "tearoom follow-up",
    "read inbox:",
    "read task history:",
    "session start: read soul.md",
    "session_reset",
    "terminal output is not delivered",
    "handled inbox_seq",
    "worker policy show",
    "worktree preference is enabled",
    "background notification",
    "project inbox",
    "task inbox",
    "inbox ack",
    "unread item",
];

const GENERIC_TITLES: [&str; 11] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "claude",
    "codex",
    "pi",
    "opencode",
    "agy",
    "antigravity",
];

fn activity_detail(msg: &str) -> Option<String> {
    let text = msg.trim();
    let lower = text.to_ascii_lowercase();
    let internal = INTERNAL_ACTIVITY_MARKERS
        .iter()
        .any(|marker| lower.contains(marker));
    (!text.is_empty() && !internal).then(|| text.to_owned())
}

fn clean_terminal_title(raw: &str) -> Option<&str> {
    let trimmed = raw
        .trim_start_matches(|c: char| {
            c.is_whitespace()
                || ('\u{2800}'..='\u{28ff}').contains(&c)
                || matches!(
                    c,
                    '✳' | '●' | '○' | '◐' | '◑' | '◒' | '◓' | '▶' | '⚡' | '·' | '•'
                )
        })
        .trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with("~/")
        || GENERIC_TITLES
            .iter()
            .any(|g| trimmed.eq_ignore_ascii_case(g))
    {
        return None;
    }
    Some(trimmed)
}

fn foreground_activity(terminal: &serde_json::Value) -> Option<String> {
    let fg = terminal.get("foreground")?.as_object()?;
    let name = fg.get("name")?.as_str()?.trim();
    if name.is_empty()
        || name.eq_ignore_ascii_case("tearoom")
        || GENERIC_TITLES.iter().any(|g| name.eq_ignore_ascii_case(g))
    {
        return None;
    }
    let root_bin = terminal["argv"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str());
    if root_bin.is_some_and(|bin| bin.eq_ignore_ascii_case(name)) {
        return None;
    }
    let cmd = fg
        .get("argv")
        .and_then(|v| v.as_array())
        .map(|args| {
            args.iter()
                .filter_map(|a| a.as_str())
                .enumerate()
                .map(|(i, s)| {
                    if i == 0 {
                        Path::new(s)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(s)
                    } else {
                        s
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| name.to_owned());
    let compact: String = cmd.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = compact.chars().take(80).collect();
    activity_detail(&clipped).map(|s| format!("Running {s}"))
}

pub fn terminal_report(terminal: &serde_json::Value) -> TerminalReport<'_> {
    let report = &terminal["status"];
    let state = report["state"].as_str().or_else(|| report.as_str());
    let activity = report["msg"]
        .as_str()
        .and_then(activity_detail)
        .or_else(|| report["title"].as_str().and_then(activity_detail))
        .or_else(|| {
            terminal["title"]
                .as_str()
                .and_then(clean_terminal_title)
                .and_then(activity_detail)
        })
        .or_else(|| {
            (state == Some("working"))
                .then(|| foreground_activity(terminal))
                .flatten()
        });
    TerminalReport {
        state,
        activity,
        kind: report["kind"].as_str(),
        progress: &report["progress"],
        reported: terminal["reported"] == true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn internal_wake_up_protocol_text_is_not_activity() {
        let doorbell = "[TEAROOM HOOK] 2 unread items in this Project (1 message)\n\
                        Read inbox: \"$TEAROOM_CLI\" project inbox --project p --bot b";
        assert_eq!(activity_detail(doorbell), None);
        assert_eq!(activity_detail("Tearoom Hook Pro..."), None);
        assert_eq!(
            activity_detail("Session start: read SOUL.md before acting."),
            None
        );
        assert_eq!(
            activity_detail("Read task history: \"$TEAROOM_CLI\" task read --task t"),
            None
        );
        assert_eq!(activity_detail("Background notification"), None);
        assert_eq!(activity_detail("Handling background notification"), None);
        assert_eq!(clean_terminal_title("agy"), None);
        assert_eq!(clean_terminal_title("antigravity"), None);
        assert_eq!(activity_detail("   \n\t "), None);
    }

    #[test]
    fn real_work_summaries_survive_activity_cleaning() {
        assert_eq!(
            activity_detail("  Running cargo test  "),
            Some("Running cargo test".into())
        );
        assert_eq!(
            activity_detail("Verified and delivered Task #13"),
            Some("Verified and delivered Task #13".into())
        );
    }

    #[test]
    fn terminal_report_cleans_activity_and_keeps_state() {
        let terminal = json!({
            "reported": true,
            "status": {"state": "working", "msg": "Tearoom Hook Pro..."}
        });
        let report = terminal_report(&terminal);
        assert_eq!(report.state, Some("working"));
        assert_eq!(report.activity, None);

        let terminal = json!({
            "reported": true,
            "status": {"state": "working", "msg": "Editing liveState.ts"}
        });
        assert_eq!(
            terminal_report(&terminal).activity.as_deref(),
            Some("Editing liveState.ts")
        );
    }

    #[test]
    fn terminal_report_falls_back_to_status_title_window_title_and_foreground() {
        let with_status_title = json!({
            "reported": true,
            "status": {"state": "working", "title": "Inspecting schema"},
            "title": "Should not override status title"
        });
        assert_eq!(
            terminal_report(&with_status_title).activity.as_deref(),
            Some("Inspecting schema")
        );

        let with_window_title = json!({
            "reported": true,
            "status": {"state": "working"},
            "title": "⠋ Running unit tests"
        });
        assert_eq!(
            terminal_report(&with_window_title).activity.as_deref(),
            Some("Running unit tests")
        );

        let generic_title_with_fg = json!({
            "reported": true,
            "argv": ["claude"],
            "status": {"state": "working"},
            "title": "~/workspace/tearoom",
            "foreground": {"pid": 42, "name": "cargo", "argv": ["/usr/bin/cargo", "test", "--lib"], "cwd": "/tmp"}
        });
        assert_eq!(
            terminal_report(&generic_title_with_fg).activity.as_deref(),
            Some("Running cargo test --lib")
        );

        let root_process_fg_is_ignored = json!({
            "reported": true,
            "argv": ["/opt/bin/my-agent"],
            "status": {"state": "working"},
            "foreground": {"pid": 42, "name": "my-agent", "argv": ["my-agent"], "cwd": "/tmp"}
        });
        assert_eq!(terminal_report(&root_process_fg_is_ignored).activity, None);
    }
}
