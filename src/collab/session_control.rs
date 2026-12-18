//! Deterministic non-interactive `/compact` command injection over `herdr-core`.
use super::hc_templates;
use super::runtime::{HcRuntime, PanelStatus, Runtime};
use crate::core::Bot;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

const COMPACT_CLIS: [&str; 7] = ["claude", "pi", "pi-real", "codex", "dsh", "agy", "opencode"];

fn resolve_cli_program(command: &[String]) -> Option<String> {
    let first = command.first()?.trim();
    if first.is_empty() {
        return None;
    }
    let effective = if command.len() == 1 {
        hc_templates::load_template(first)
            .and_then(|t| t.command.split_whitespace().next().map(str::to_owned))
            .unwrap_or_else(|| first.to_owned())
    } else {
        first.to_owned()
    };
    PathBuf::from(effective)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.trim_end_matches(".exe").to_ascii_lowercase())
}

/// Whether this Bot's CLI declares non-interactive `/compact` support.
pub fn cli_supports_compact(command: &[String]) -> bool {
    resolve_cli_program(command).is_some_and(|prog| COMPACT_CLIS.contains(&prog.as_str()))
}

/// Inject `/compact` into a live, non-working, non-blocked Bot `hc` terminal
/// without `caller`, so `herdr-core` never wraps the slash command in `<hc>` tags.
pub fn compact_bot_session(
    runtime: &HcRuntime,
    panel: &str,
    project_id: &str,
    bot: &Bot,
    instructions: Option<&str>,
) -> Result<Value> {
    if !cli_supports_compact(&bot.command) {
        bail!(
            "Bot {:?} CLI does not declare non-interactive /compact support; use `tearoom project new-session` or open the terminal",
            bot.name
        );
    }
    let note = instructions.map(str::trim).unwrap_or("");
    if note.chars().any(char::is_control) {
        bail!("compact instructions must be a single line without control characters");
    }
    let Some((address, status)) = runtime.bot_terminal(panel, project_id, &bot.id)? else {
        bail!("Bot session is not running");
    };
    match status {
        PanelStatus::Working => {
            bail!("Bot is currently working; wait for the turn to finish before compacting")
        }
        PanelStatus::Blocked => {
            bail!("Bot terminal is blocked; open the terminal to resolve it first")
        }
        PanelStatus::Missing => bail!("Bot session is not running"),
        PanelStatus::Idle | PanelStatus::Done | PanelStatus::Unknown => {}
    }
    let text = if note.is_empty() {
        "/compact".to_owned()
    } else {
        format!("/compact {note}")
    };
    let mut params = json!({"terminal": address, "text": text});
    if status == PanelStatus::Idle {
        params["if"] = json!("idle");
    }
    let res = runtime
        .client
        .call_existing("terminal.send", params, runtime.timeout)?;
    Ok(json!({
        "project": project_id,
        "bot": bot.id,
        "panel": panel,
        "address": address,
        "command": text,
        "sent": true,
        "started": res["started"].as_bool(),
    }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::hc::HcClient;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::time::Duration;

    fn test_bot(cmd: &[&str]) -> Bot {
        Bot {
            id: "bot-1".into(),
            name: "Lead".into(),
            command: cmd.iter().map(|s| (*s).to_owned()).collect(),
            created: "2026-12-18T00:00:00Z".into(),
        }
    }

    fn mock_hc(
        replies: Vec<String>,
    ) -> (
        tempfile::TempDir,
        HcRuntime,
        std::thread::JoinHandle<Vec<Value>>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("mock-hc.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let mut calls = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                calls.push(serde_json::from_str(&line).unwrap());
                writeln!(stream, "{reply}").unwrap();
            }
            calls
        });
        let runtime = HcRuntime {
            client: HcClient::new(&sock),
            timeout: Duration::from_secs(2),
            workspace_label: Some("ws".into()),
            strict_hc: false,
        };
        (dir, runtime, server)
    }

    #[test]
    fn compact_sends_raw_command_without_caller_and_guards_idle_only() {
        let list_idle = json!({
            "jsonrpc": "2.0", "id": 1,
            "result": {"terminals": [{
                "address": "t5", "name": "tr-panel", "state": "live",
                "labels": {"tearoom.workspace": "ws", "tearoom.project": "p1", "tearoom.bot": "bot-1"},
                "status": {"state": "idle"}
            }]}
        })
        .to_string();
        let send_ok = json!({"jsonrpc": "2.0", "id": 1, "result": {"started": false}}).to_string();
        let list_done = json!({
            "jsonrpc": "2.0", "id": 1,
            "result": {"terminals": [{
                "address": "t5", "name": "tr-panel", "state": "live",
                "labels": {"tearoom.workspace": "ws", "tearoom.project": "p1", "tearoom.bot": "bot-1"},
                "status": {"state": "done"}
            }]}
        })
        .to_string();

        let (_dir, runtime, server) = mock_hc(vec![list_idle, send_ok.clone(), list_done, send_ok]);
        let bot = test_bot(&["claude"]);

        let res1 = compact_bot_session(&runtime, "tr-panel", "p1", &bot, None).unwrap();
        assert_eq!(res1["command"], "/compact");
        let res2 =
            compact_bot_session(&runtime, "tr-panel", "p1", &bot, Some("keep decisions")).unwrap();
        assert_eq!(res2["command"], "/compact keep decisions");

        let calls = server.join().unwrap();
        assert_eq!(calls[1]["method"], "terminal.send");
        assert!(calls[1]["params"].get("caller").is_none());
        assert_eq!(calls[1]["params"]["text"], "/compact");
        assert_eq!(calls[1]["params"]["if"], "idle");

        assert_eq!(calls[3]["method"], "terminal.send");
        assert!(calls[3]["params"].get("caller").is_none());
        assert!(calls[3]["params"].get("if").is_none());
        assert_eq!(calls[3]["params"]["text"], "/compact keep decisions");
    }

    #[test]
    fn compact_rejects_working_blocked_missing_control_chars_and_unsupported_clis() {
        let bot = test_bot(&["dsh", "tui"]);
        let unsupported = test_bot(&["aider"]);
        let list_working = json!({
            "jsonrpc": "2.0", "id": 1,
            "result": {"terminals": [{
                "address": "t5", "name": "tr-panel", "state": "live",
                "labels": {"tearoom.workspace": "ws", "tearoom.project": "p1", "tearoom.bot": "bot-1"},
                "status": {"state": "working"}
            }]}
        })
        .to_string();
        let list_blocked = json!({
            "jsonrpc": "2.0", "id": 1,
            "result": {"terminals": [{
                "address": "t5", "name": "tr-panel", "state": "live",
                "labels": {"tearoom.workspace": "ws", "tearoom.project": "p1", "tearoom.bot": "bot-1"},
                "status": {"state": "blocked", "kind": "permission"}
            }]}
        })
        .to_string();
        let list_empty =
            json!({"jsonrpc": "2.0", "id": 1, "result": {"terminals": []}}).to_string();
        let (_dir, runtime, server) = mock_hc(vec![list_working, list_blocked, list_empty]);

        assert!(compact_bot_session(&runtime, "tr-panel", "p1", &unsupported, None).is_err());
        assert!(compact_bot_session(&runtime, "tr-panel", "p1", &bot, Some("a\nb")).is_err());
        assert!(compact_bot_session(&runtime, "tr-panel", "p1", &bot, None).is_err());
        assert!(compact_bot_session(&runtime, "tr-panel", "p1", &bot, None).is_err());
        assert!(compact_bot_session(&runtime, "tr-panel", "p1", &bot, None).is_err());
        server.join().unwrap();
    }
}
