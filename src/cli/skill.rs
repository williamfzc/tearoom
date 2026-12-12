//! Progressive-disclosure Agent skill guides and OSC 7501 status adapters.
//! Owns `tearoom skill [topic]` (and `--skill`) routing without touching Store state.
use super::parse;
use anyhow::{bail, Result};

pub(super) fn skill_command(raw: &[String]) -> Result<()> {
    let parsed = parse(
        raw,
        &[],
        &["pi-extension", "opencode-plugin", "osc-adapter"],
    )?;
    if parsed.help(
        "Usage: tearoom skill [decisions|tasks|workers|wakes|ops] [--pi-extension | --opencode-plugin | --osc-adapter]",
    ) {
        return Ok(());
    }
    let has_adapter = parsed.switches.contains("pi-extension")
        || parsed.switches.contains("opencode-plugin")
        || parsed.switches.contains("osc-adapter");
    if parsed.positional.len() > 1 {
        bail!("expected at most one skill topic (decisions, tasks, workers, wakes, ops)");
    }
    if has_adapter && !parsed.positional.is_empty() {
        bail!("cannot combine a skill topic with an adapter flag");
    }
    if parsed.switches.contains("pi-extension") {
        print!("{}", include_str!("../../scripts/pi-hc-status.ts"));
    } else if parsed.switches.contains("opencode-plugin") {
        print!("{}", include_str!("../../scripts/opencode-hc-status.js"));
    } else if parsed.switches.contains("osc-adapter") {
        print!("{}", include_str!("../osc-adapter.txt"));
    } else if let Some(topic) = parsed.positional.first().map(String::as_str) {
        match topic {
            "decisions" => print!("{}", include_str!("../skills/decisions.txt")),
            "tasks" => print!("{}", include_str!("../skills/tasks.txt")),
            "workers" => print!("{}", include_str!("../skills/workers.txt")),
            "wakes" => print!("{}", include_str!("../skills/wakes.txt")),
            "ops" => print!("{}", include_str!("../skills/ops.txt")),
            other => bail!(
                "unknown skill topic {other:?}; valid topics: decisions, tasks, workers, wakes, ops"
            ),
        }
    } else {
        print!("{}", include_str!("../skill.txt"));
    }
    Ok(())
}
