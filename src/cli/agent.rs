//! `tearoom agent probe`: quick isolated readiness check over embedded
//! `herdr-core` so operators can verify OSC 7501 support, `idle`/`done`
//! behavior, `hc` templates, or `{prompt}` Worker mode before assigning work.
use super::{parse, print_json, require};
use crate::collab::{hc_templates, terminal_report};
use crate::hc::HcClient;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(super) fn agent_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!(
            "Usage: tearoom agent probe --command <program> [--arg <arg>...] [--timeout-secs <n>]"
        )
    };
    match action.as_str() {
        "-h" | "--help" | "help" => {
            println!("Usage: tearoom agent probe --command <program> [--arg <arg>...] [--timeout-secs <n>] [--cwd <dir>]");
            Ok(())
        }
        "probe" => probe(rest),
        _ => bail!("unknown agent command {action:?}"),
    }
}

fn probe(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["command", "arg", "timeout-secs", "cwd"], &[])?;
    if a.help(
        "Usage: tearoom agent probe --command <program> [--arg <arg>...] [--timeout-secs <n>] [--cwd <dir>]",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("command"), "--command")?;
    let mut command = vec![a.get("command").to_owned()];
    command.extend(a.repeated.get("arg").cloned().unwrap_or_default());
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

    let cwd = if a.get("cwd").is_empty() {
        std::env::current_dir()?.display().to_string()
    } else {
        a.get("cwd").to_owned()
    };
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
        "Process exited during startup probe; check auth/flags or use `{prompt}` Tier-2 Worker mode."
    } else if matches!(state.as_deref(), Some("blocked" | "error")) {
        "Terminal reported blocked/error (likely trust or login prompt); clear it interactively once via `tearoom hc`."
    } else if osc7501 && matches!(state.as_deref(), Some("idle" | "done")) {
        "Tier-1 ready: OSC 7501 reported a knock-ready state (`idle` or `done`)."
    } else if quiet_template {
        "Tier-3 ready: opted into `herdr-core` template `ready: quiet` (no OSC 7501 blocked detection)."
    } else {
        "No OSC 7501 observed within timeout; add an OSC hook (`tearoom skill --osc-adapter`), use `{prompt}` for Workers, or create an hc template with `ready: quiet`."
    };

    print_json(&json!({
        "command": command,
        "osc7501": osc7501,
        "observedState": state,
        "exited": exited,
        "exitCode": exit_code,
        "hcTemplate": template.as_ref().map(|t| json!({"name": t.name, "readyQuiet": t.ready_quiet})),
        "botReady": bot_ready,
        "recommendation": recommendation,
    }))
}
