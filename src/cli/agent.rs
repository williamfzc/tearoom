//! `tearoom agent probe`: quick isolated readiness check over embedded
//! `herdr-core` so operators can verify OSC 7501 support, `idle`/`done`
//! behavior, `hc` templates, or `{prompt}` Worker mode before assigning work.
use super::{parse, print_json};
use crate::collab::{hc_templates, terminal_report};
use crate::hc::HcClient;
use crate::store::Store;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PROBE_USAGE: &str = "Usage: tearoom agent probe (--command <program> [--arg <arg>...] | --bot <bot>) [--timeout-secs <n>] [--cwd <dir>]";

pub(super) fn agent_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("{PROBE_USAGE}")
    };
    match action.as_str() {
        "-h" | "--help" | "help" => {
            println!("{PROBE_USAGE}");
            Ok(())
        }
        "probe" => probe(rest),
        _ => bail!("unknown agent command {action:?}"),
    }
}

fn probe(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["command", "arg", "bot", "timeout-secs", "cwd"], &[])?;
    if a.help(PROBE_USAGE) {
        return Ok(());
    }
    a.no_positional()?;
    let mut bot_home: Option<PathBuf> = None;
    let bot_ref = a.get("bot").trim();
    let bot = if !bot_ref.is_empty() {
        let store = super::open_store()?;
        let loaded = store.resolve_bot(bot_ref)?;
        bot_home = Some(store.bot_home_dir(&loaded.id));
        Some(loaded)
    } else {
        None
    };

    let cmd_flag = a.get("command");
    let extra_args = a.repeated.get("arg").cloned().unwrap_or_default();
    let command = if !cmd_flag.trim().is_empty() {
        let mut cmd = vec![cmd_flag.to_owned()];
        cmd.extend(extra_args);
        cmd
    } else if let Some(loaded) = &bot {
        if !extra_args.is_empty() {
            bail!("--arg requires --command");
        }
        if loaded.command.is_empty() {
            bail!("bot {:?} has no command", loaded.name);
        }
        loaded.command.clone()
    } else {
        bail!("--command or --bot is required");
    };

    let timeout_secs: u64 = if a.get("timeout-secs").is_empty() {
        10
    } else {
        a.get("timeout-secs")
            .parse()
            .map_err(|_| anyhow::anyhow!("--timeout-secs must be a positive integer"))?
    };
    if timeout_secs == 0 {
        bail!("--timeout-secs must be at least 1");
    }

    let template = hc_templates::load_template(&command[0]);
    let launch_with_prompt = command.iter().any(|arg| arg.contains("{prompt}"));
    if launch_with_prompt {
        return print_json(&json!({
            "command": command,
            "mode": "launch_with_prompt",
            "osc7501": false,
            "workerReady": true,
            "botReady": false,
            "recommendation": "Ready for Tier-2 one-shot Workers (`worker spawn --command ... --arg '{prompt}'`); settles on process exit and `worker report`."
        }));
    }

    let cwd = resolve_probe_cwd(a.get("cwd"), bot_home.as_deref())?;
    let client = HcClient::from_env()?;
    let rpc_timeout = Duration::from_secs(15);
    let name = format!("tr-probe-{}", std::process::id());
    let launched = client.call(
        "terminal.run",
        json!({
            "argv": command,
            "cwd": cwd,
            "name": name,
            "no_parent": true,
            "no_notify": true,
            "labels": {"tearoom.probe": "true"}
        }),
        rpc_timeout,
    )?;
    let address = launched["address"].as_str().unwrap_or(&name).to_owned();

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut observed: Option<Value> = None;
    let mut exited = false;
    let mut exit_code: Option<i64> = None;
    while Instant::now() < deadline {
        if let Ok(term) = client.call_existing(
            "terminal.get",
            json!({"terminal": &address}),
            Duration::from_secs(5),
        ) {
            if term["state"].as_str() != Some("live") {
                exited = true;
                exit_code = term["exit_code"].as_i64();
                observed = Some(term);
                break;
            }
            let report = terminal_report(&term);
            let done_probing = matches!(report.state, Some("idle" | "done" | "blocked" | "error"));
            if report.reported || report.state.is_some() {
                observed = Some(term);
                if done_probing {
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let output = client
        .call_existing(
            "terminal.read",
            json!({"terminal": &address, "lines": 20}),
            Duration::from_secs(5),
        )
        .ok()
        .and_then(|v| v["text"].as_str().map(trim_probe_output))
        .filter(|s| !s.is_empty());
    let _ = client.call_existing("terminal.kill", json!({"terminal": &address}), rpc_timeout);

    let state = observed
        .as_ref()
        .and_then(|t| terminal_report(t).state)
        .map(str::to_owned);
    let osc7501 = observed
        .as_ref()
        .is_some_and(|t| terminal_report(t).reported || terminal_report(t).state.is_some());
    let quiet_template = template.as_ref().is_some_and(|t| t.ready_quiet);
    let bot_ready = matches!(state.as_deref(), Some("idle" | "done")) || quiet_template;
    let recommendation = if exited {
        match exit_code {
            Some(code) if code != 0 => format!(
                "Process exited with code {code}; check command or flags in the output below (or use `{{prompt}}` for one-shot Workers)."
            ),
            _ => "Process exited during startup probe; check flags or use `{prompt}` Tier-2 Worker mode.".into(),
        }
    } else if matches!(state.as_deref(), Some("blocked" | "error")) {
        format!(
            "Command started and OSC 7501 works, but it paused on an interactive prompt in {cwd} (e.g. folder trust or sign-in). Confirm it once in the Bot terminal when launched."
        )
    } else if osc7501 && matches!(state.as_deref(), Some("idle" | "done")) {
        "Tier-1 ready: OSC 7501 reported a knock-ready state (`idle` or `done`).".into()
    } else if quiet_template {
        "Tier-3 ready: opted into `herdr-core` template `ready: quiet` (no OSC 7501 blocked detection).".into()
    } else {
        format!(
            "Process stayed running, but no OSC 7501 arrived within {timeout_secs}s (check output for update/login prompts, add an OSC hook via `tearoom --skill --osc-adapter`, or use an hc `ready: quiet` template)."
        )
    };

    print_json(&json!({
        "command": command,
        "cwd": cwd,
        "osc7501": osc7501,
        "observedState": state,
        "exited": exited,
        "exitCode": exit_code,
        "output": output,
        "hcTemplate": template.as_ref().map(|t| json!({"name": t.name, "readyQuiet": t.ready_quiet})),
        "botReady": bot_ready,
        "recommendation": recommendation,
    }))
}

fn resolve_probe_cwd(explicit: &str, bot_home: Option<&Path>) -> Result<String> {
    let current = std::env::current_dir()?;
    Ok(resolve_probe_cwd_from(
        explicit,
        bot_home,
        &current,
        Store::workspace_root().ok().as_deref(),
        std::env::var_os("HOME").map(PathBuf::from).as_deref(),
    )
    .display()
    .to_string())
}

fn resolve_probe_cwd_from(
    explicit: &str,
    bot_home: Option<&Path>,
    current: &Path,
    workspace_root: Option<&Path>,
    home: Option<&Path>,
) -> PathBuf {
    let explicit = explicit.trim();
    if !explicit.is_empty() {
        return PathBuf::from(explicit);
    }
    if let Some(dir) = bot_home.filter(|p| p.is_dir()) {
        return dir.to_path_buf();
    }
    if current.parent().is_some() {
        return current.to_path_buf();
    }
    if let Some(ws) = workspace_root.filter(|p| p.is_dir()) {
        return ws.to_path_buf();
    }
    if let Some(h) = home.filter(|p| p.is_dir()) {
        return h.to_path_buf();
    }
    current.to_path_buf()
}

fn trim_probe_output(raw: &str) -> String {
    let kept: Vec<&str> = raw
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let t = line.trim();
            !t.is_empty()
                && !(t.chars().count() >= 4
                    && t.chars()
                        .all(|c| matches!(c, '─' | '━' | '═' | '-' | '=' | '_')))
        })
        .collect();
    let tail = if kept.len() > 10 {
        &kept[kept.len() - 10..]
    } else {
        &kept[..]
    };
    let joined = tail.join("\n");
    if joined.chars().count() <= 600 {
        return joined;
    }
    let start_byte = joined
        .char_indices()
        .rev()
        .nth(599)
        .map_or(0, |(idx, _)| idx);
    format!("…{}", &joined[start_byte..])
}

/// Resolve an Agent preset to its Worker launch argv.
pub(super) fn resolve_agent_command(preset: &str, model: &str) -> Result<Vec<String>> {
    let name = preset.trim();
    if name.is_empty() {
        bail!("--agent cannot be empty")
    }
    let mut command = vec![name.to_owned()];
    match name {
        "codex" => command.extend(
            [
                "--no-daemon",
                "--dangerously-bypass-approvals-and-sandbox",
                "-c",
                "shell_environment_policy.inherit=all",
                "-c",
                "check_for_update_on_startup=false",
            ]
            .map(str::to_owned),
        ),
        "trae" | "traecli" | "traex" => {
            if name == "trae" && command_available("traecli") {
                command[0] = "traecli".into();
            }
            command.extend(["--permission-mode", "bypass_permissions"].map(str::to_owned));
        }
        "claude" | "agy" => command.push("--dangerously-skip-permissions".into()),
        "pi" => {
            if command_available("pi-real") {
                command[0] = "pi-real".into();
            }
        }
        "opencode" => {}
        _ if name.contains('/') || command_available(name) => {}
        _ => bail!("Agent preset {name:?} is not installed"),
    }
    let model = model.trim();
    if !model.is_empty() {
        command.extend(["--model".to_owned(), model.to_owned()]);
    }
    crate::collab::ensure_pi_lifecycle(&command)
}
fn command_available(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}
#[cfg(test)]
mod tests {
    use super::{resolve_agent_command, resolve_probe_cwd_from, trim_probe_output};
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    #[test]
    fn codex_preset_disables_startup_update_check() {
        let command = resolve_agent_command("codex", "").unwrap();
        assert!(command
            .windows(2)
            .any(|args| args == ["-c", "check_for_update_on_startup=false"]));
    }

    #[test]
    fn trim_probe_output_drops_blanks_rules_and_bounds_utf8_tail() {
        let raw = "\n───────\nline1\n  \n======\nline2\nline3\n";
        assert_eq!(trim_probe_output(raw), "line1\nline2\nline3");

        let twelve = (1..=12)
            .map(|i| format!("row{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let tailed = trim_probe_output(&twelve);
        assert!(!tailed.contains("row2\n"));
        assert!(tailed.starts_with("row3\n"));
        assert!(tailed.ends_with("row12"));

        let cjk = "测试文字".repeat(200);
        let truncated = trim_probe_output(&cjk);
        assert!(truncated.starts_with('…'));
        assert!(truncated.chars().count() <= 601);
    }

    #[test]
    fn resolve_probe_cwd_prefers_explicit_bot_non_root_then_workspace_and_home() {
        let dir = tempdir().unwrap();
        let bot = dir.path().join("bot");
        let ws = dir.path().join("ws");
        let home = dir.path().join("home");
        let cur = dir.path().join("cur");
        for p in [&bot, &ws, &home, &cur] {
            fs::create_dir_all(p).unwrap();
        }
        assert_eq!(
            resolve_probe_cwd_from("/tmp/custom", Some(&bot), &cur, Some(&ws), Some(&home)),
            Path::new("/tmp/custom")
        );
        assert_eq!(
            resolve_probe_cwd_from("", Some(&bot), &cur, Some(&ws), Some(&home)),
            bot
        );
        assert_eq!(
            resolve_probe_cwd_from("", None, &cur, Some(&ws), Some(&home)),
            cur
        );
        assert_eq!(
            resolve_probe_cwd_from("", None, Path::new("/"), Some(&ws), Some(&home)),
            ws
        );
        let missing_ws = dir.path().join("missing");
        assert_eq!(
            resolve_probe_cwd_from("", None, Path::new("/"), Some(&missing_ws), Some(&home)),
            home
        );
    }
}
