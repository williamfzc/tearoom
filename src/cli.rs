//! CLI boundary: Format-6 command routing, argument parsing, output, and
//! exit codes. Store and collaboration modules own invariants; subcommands
//! own presentation.
mod agent;
mod bots;
mod project_inbox;
mod project_write;
mod projects;
mod queue;
mod server;
mod service;
mod skill;
mod task_session;
mod task_write;
mod tasks;
mod views;
mod wakes;
mod worker_policy;
mod workers;

use crate::collab::{runtime::HcRuntime, workspace_label};
use crate::core::{OWNER_AUTHOR, RUNTIME_AUTHOR};
use crate::hc::HcClient;
use crate::store::Store;
use anyhow::{anyhow, bail, ensure, Result};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const HELP: &str = "tearoom — Bots, Projects, Tasks, Workers, and durable Records\n\n\
Usage: tearoom <command> [flags]\n\n\
Everyday work:\n\
  bot       create, edit, list, or delete Bots\n\
  project   create, organize, and message Projects\n\
  task      create, inspect, and transition Tasks\n\
  worker    spawn, inspect, report, and stop one-shot Workers\n\
  wake      create, list, pause, trigger, or cancel Project Wakes\n\n\
Runtime and recovery:\n\
  agent     probe CLI readiness over embedded hc\n\
  mcp       run the stdio MCP Apps server for AI host panels\n\
  server    run the headless Web UI gateway or manage device pairings\n\
  service   manage the local collaboration service and inbox\n\
  hc        inspect or manage embedded terminals\n\
  skill     print the Agent guide or OSC status adapters\n\n\
Options:\n\
  --skill   print the Agent guide (alias for skill)\n\
  --version show build and store format information\n\n\
Environment:\n\
  TEAROOM_HOME       workspace directory (default ~/.tearoom)\n\
  TEAROOM_ACTOR      default Bot author for project/task writes\n\
  TEAROOM_PROJECT    Project id for a Bot session\n\
  TEAROOM_TASK       Task id for a Worker session\n\
  TEAROOM_WORKER     Worker id for a Worker session\n\
  TEAROOM_IDLE_SECS  idle release limit in seconds (default 1800; 0 disables service auto-exit)\n\
  TEAROOM_HC_AUTOSTART=0 refuses embedded hc autostart\n\n\
Use \"tearoom <command> --help\" for more information.\n";

pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match execute(&args) {
        Ok(()) => 0,
        Err(error) => {
            let detail = format!("{error:#}");
            eprintln!("{detail}");
            if is_format_or_missing_workspace(&detail) {
                4
            } else {
                1
            }
        }
    }
}

fn is_format_or_missing_workspace(detail: &str) -> bool {
    detail.contains("no workspace")
        || detail.contains("incompatible store format")
        || detail.contains("legacy store format")
        || detail.contains("incompatible legacy workspace")
}

fn execute(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        print!("{HELP}");
        return Ok(());
    };
    match command.as_str() {
        "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        "--version" => {
            println!(
                "tearoom version={} commit={} store-format=6",
                option_env!("TEAROOM_BUILD_VERSION").unwrap_or("dev"),
                option_env!("TEAROOM_BUILD_COMMIT").unwrap_or("unknown")
            );
            Ok(())
        }
        "skill" | "--skill" => skill::skill_command(rest),
        "agent" => agent::agent_command(rest),
        "bot" => bots::bot_command(rest),
        "project" => projects::project_command(rest),
        "task" => tasks::task_command(rest),
        "wake" => wakes::wake_command(rest),
        "worker" => workers::worker_command(rest),
        "mcp" => crate::mcp::run(rest),
        "server" => server::server_command(rest),
        "service" => service::service_command(rest),
        "__service" => service::run_service(),
        "room" | "send" | "read" => {
            bail!("unknown command {command:?}; use project/task/worker (Format-6)")
        }
        _ => bail!("unknown command {command:?}"),
    }
}

pub(crate) fn auto_resume_service(root: &std::path::Path) -> Result<bool> {
    service::auto_resume(root)
}
pub(super) fn open_store() -> Result<Store> {
    Store::open_default()
}
pub(super) fn hc_runtime(store: &Store) -> Result<HcRuntime> {
    Ok(HcRuntime {
        client: HcClient::from_env()?,
        timeout: Duration::from_secs(30),
        workspace_label: Some(workspace_label(store.root())?),
        strict_hc: false,
    })
}
pub(super) fn print_json(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string(value)?);
    Ok(())
}
pub(super) fn split_refs(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub(super) fn require(value: &str, flag: &str) -> Result<()> {
    ensure!(!value.trim().is_empty(), "{flag} is required");
    Ok(())
}
pub(super) fn parse_seq(raw: &str) -> Result<u64> {
    if raw.is_empty() {
        Ok(0)
    } else {
        raw.trim_start_matches('e')
            .parse()
            .map_err(|_| anyhow!("invalid sequence"))
    }
}
pub(super) fn parse_tail(raw: &str) -> Result<Option<usize>> {
    if raw.is_empty() {
        Ok(None)
    } else {
        raw.parse()
            .map(Some)
            .map_err(|_| anyhow!("invalid --tail count"))
    }
}

/// An environment value that is set and not blank; a blank one counts as unset.
pub(super) fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

pub(super) fn parse_ack_up_to(actor: &str, raw: Option<&str>) -> Result<Option<u64>> {
    let Some(raw) = raw else { return Ok(None) };
    let seq = raw.parse::<u64>().unwrap_or(0);
    ensure!(seq > 0, "--ack-up-to must be a positive inbox sequence");
    ensure!(
        actor != OWNER_AUTHOR,
        "--ack-up-to requires a Bot actor (--as or TEAROOM_ACTOR)"
    );
    Ok(Some(seq))
}

pub(super) fn print_record_with_ack(
    store: &Store,
    actor: &str,
    record: &crate::core::Record,
    ack: Option<(&str, u64)>,
) -> Result<()> {
    let Some((project, up_to)) = ack else {
        return print_json(record);
    };
    let mut value = serde_json::to_value(record)?;
    value["acknowledged"] = serde_json::json!(store.ack_inbox(project, actor, up_to)?);
    print_json(&value)
}

/// Sign writes as an explicit author, the managed Bot, or the owner.
pub(super) fn author(store: &Store, flag: Option<&str>) -> Result<String> {
    let named = match flag.map(str::trim) {
        Some("") => bail!("--as cannot be empty"),
        Some(name) => Some(name.to_owned()),
        None => env("TEAROOM_ACTOR"),
    };
    match named.as_deref() {
        None => match std::env::current_dir() {
            Ok(cwd) => Ok(store.bot_id_at_path(&cwd)?.unwrap_or(OWNER_AUTHOR.into())),
            Err(_) => Ok(OWNER_AUTHOR.into()),
        },
        Some(OWNER_AUTHOR) => Ok(OWNER_AUTHOR.to_owned()),
        Some(RUNTIME_AUTHOR) => {
            bail!("author \"tearoom\" is reserved for runtime state events")
        }
        Some(name) => Ok(store.resolve_bot(name)?.id),
    }
}

/// The Worker this process runs as, if any: its id and the Task it is bound to.
pub(super) fn worker_identity() -> Option<(String, String)> {
    Some((env("TEAROOM_WORKER")?, env("TEAROOM_TASK")?))
}

/// A Worker may read anything and write only what its own Task allows; every
/// other mutation is refused here, naming what it was refused for.
pub(super) fn refuse_worker(action: &str) -> Result<()> {
    ensure!(env("TEAROOM_WORKER").is_none(), "a Worker may not {action}");
    Ok(())
}

#[derive(Default)]
pub(super) struct Args {
    pub values: HashMap<String, String>,
    pub repeated: HashMap<String, Vec<String>>,
    pub switches: HashSet<String>,
    pub positional: Vec<String>,
}

pub(super) fn parse(args: &[String], values: &[&str], switches: &[&str]) -> Result<Args> {
    let mut out = Args::default();
    let mut i = 0;
    let mut literal = false;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" && !literal {
            literal = true;
        } else if literal || !arg.starts_with('-') || arg == "-" {
            out.positional.push(arg.clone());
        } else if matches!(arg.as_str(), "--help" | "-h") {
            out.switches.insert("help".into());
        } else {
            let flag = arg
                .strip_prefix("--")
                .ok_or_else(|| anyhow!("unknown flag {arg:?}"))?;
            let (name, inline) = flag
                .split_once('=')
                .map_or((flag, None), |(n, v)| (n, Some(v.to_owned())));
            if switches.contains(&name) && inline.is_none() {
                out.switches.insert(name.to_owned());
            } else {
                ensure!(values.contains(&name), "unknown flag --{name}");
                let value = match inline {
                    Some(v) => v,
                    None => {
                        i += 1;
                        args.get(i)
                            .ok_or_else(|| anyhow!("--{name} requires a value"))?
                            .clone()
                    }
                };
                out.values.insert(name.to_owned(), value.clone());
                out.repeated.entry(name.to_owned()).or_default().push(value);
            }
        }
        i += 1;
    }
    Ok(out)
}

impl Args {
    pub fn get(&self, name: &str) -> &str {
        self.values.get(name).map(String::as_str).unwrap_or("")
    }
    pub fn help(&self, usage: &str) -> bool {
        self.switches
            .contains("help")
            .then(|| println!("{usage}"))
            .is_some()
    }
    pub fn no_positional(&self) -> Result<()> {
        ensure!(
            self.positional.is_empty(),
            "unexpected argument {:?}",
            self.positional[0]
        );
        Ok(())
    }
}
