//! CLI entry point, argument parsing, and shared single-workspace access.
mod bots;
mod room_delete;
mod room_info;
mod room_observe;
mod rooms;
mod send_read;
mod service;

use crate::collab::runtime::HcRuntime;
use crate::collab::workspace_label;
use crate::hc::HcClient;
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const HELP: &str = "tearoom — Bots, Rooms, and durable Records\n\n\
Usage: tearoom <command> [flags]\n\n\
Everyday work:\n\
  bot       create, edit, list, or delete Bots\n\
  room      create or organize management and task Rooms\n\
  send      write a message or progress transition to a Room\n\
  read      read a Room's immutable Record stream\n\n\
Runtime and recovery:\n\
  service   manage the local collaboration service and deliveries\n\
  hc        inspect or manage embedded terminals\n\
  skill     print the Agent guide\n\n\
Options:\n\
  --version show build and store format information\n\n\
Environment:\n\
  TEAROOM_HOME   workspace directory override (default ~/.tearoom)\n\
  TEAROOM_ACTOR  default author for send --as\n\
  TEAROOM_IDLE_SECS  idle time before panels are released and the service exits (default 1800)\n\
  TEAROOM_HC_AUTOSTART  set to 0 to never start an hc core; hc must already be running\n\n\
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
    if command == "--help" || command == "-h" {
        print!("{HELP}");
        return Ok(());
    }
    if command == "--version" {
        println!(
            "tearoom version={} commit={} store-format=5",
            option_env!("TEAROOM_BUILD_VERSION").unwrap_or("dev"),
            option_env!("TEAROOM_BUILD_COMMIT").unwrap_or("unknown")
        );
        return Ok(());
    }
    if command == "skill" {
        let parsed = parse(rest, &[], &["pi-extension"])?;
        if parsed.help(
            "Usage: tearoom skill [--pi-extension]\n\nPrint the Agent guide, or print the Pi lifecycle extension with --pi-extension.",
        ) {
            return Ok(());
        }
        parsed.no_positional()?;
        if parsed.switches.contains("pi-extension") {
            print!("{}", include_str!("../scripts/pi-hc-status.ts"));
        } else {
            print!("{}", include_str!("skill.txt"));
        }
        return Ok(());
    }
    match command.as_str() {
        "bot" => bots::bot_command(rest),
        "room" => rooms::room_command(rest),
        "send" => send_read::send_command(rest),
        "read" => send_read::read_command(rest),
        "service" => service::service_command(rest),
        "__service" => service::run_service(),
        _ => bail!("unknown command {command:?}"),
    }
}

pub(super) fn open_store() -> Result<Store> {
    Store::open_default()
}

pub(super) fn hc_runtime(store: &Store) -> Result<HcRuntime> {
    Ok(HcRuntime {
        client: HcClient::from_env()?,
        timeout: Duration::from_secs(30),
        workspace_label: Some(workspace_label(store.root())?),
        caller: None,
    })
}

pub(super) fn print_json(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string(value)?);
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
    let mut result = Args::default();
    let mut i = 0;
    let mut literal = false;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" && !literal {
            literal = true;
            i += 1;
            continue;
        }
        if literal || !arg.starts_with('-') || arg == "-" {
            result.positional.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--help" || arg == "-h" {
            result.switches.insert("help".into());
            i += 1;
            continue;
        }
        let Some(flag) = arg.strip_prefix("--") else {
            bail!("unknown flag {arg:?}");
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, val)) => (name, Some(val.to_owned())),
            None => (flag, None),
        };
        if switches.contains(&name) && inline.is_none() {
            result.switches.insert(name.to_owned());
            i += 1;
        } else if values.contains(&name) {
            let value = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    args.get(i)
                        .ok_or_else(|| anyhow!("--{name} requires a value"))?
                        .clone()
                }
            };
            result.values.insert(name.to_owned(), value.clone());
            result
                .repeated
                .entry(name.to_owned())
                .or_default()
                .push(value);
            i += 1;
        } else {
            bail!("unknown flag --{name}");
        }
    }
    Ok(result)
}

impl Args {
    pub fn get(&self, name: &str) -> &str {
        self.values.get(name).map(String::as_str).unwrap_or("")
    }

    pub fn help(&self, usage: &str) -> bool {
        if self.switches.contains("help") {
            println!("{usage}");
            true
        } else {
            false
        }
    }

    pub fn no_positional(&self) -> Result<()> {
        if let Some(first) = self.positional.first() {
            bail!("unexpected argument {first:?}");
        }
        Ok(())
    }
}
