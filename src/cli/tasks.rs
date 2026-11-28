//! External intake and explicit CLI selection of the local task list Store.

use super::{execute, parse, print_json, signature};
use crate::{collab::progress::room_progress, core::Room, tasks};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::path::PathBuf;

const TASK_HELP: &str = "Usage: tearoom task add --title <text> [--note <text>] [--as <author>]\n       tearoom task list\n       tearoom task bind --room <room> (--directory <dir> | --managed)";
const SCOPE_HELP: &str = "Usage: tearoom --task-list <room|role|send|read|tree|collab> [flags]";

#[derive(Serialize)]
struct ListedRoom {
    #[serde(flatten)]
    room: Room,
    progress: &'static str,
    directory: Option<PathBuf>,
}

pub(super) fn task_command(args: &[String]) -> Result<()> {
    let Some((action, args)) = args.split_first() else {
        println!("{TASK_HELP}");
        return Ok(());
    };
    let options = match action.as_str() {
        "add" => &["title", "note", "as"][..],
        "list" => &[],
        "bind" => &["room", "directory"],
        "--help" | "-h" => {
            println!("{TASK_HELP}");
            return Ok(());
        }
        _ => bail!("unknown task command {action:?}"),
    };
    let switches: &[&str] = if action == "bind" { &["managed"] } else { &[] };
    let args = parse(args, options, switches)?;
    if args.help(TASK_HELP) {
        return Ok(());
    }
    args.no_positional()?;
    match action.as_str() {
        "add" => print_json(&tasks::create(
            args.get("title"),
            Some(args.get("note")),
            &signature(args.get("as")),
        )?),
        "bind" => bind(&args),
        _ => list(),
    }
}

fn list() -> Result<()> {
    let mut list = Vec::new();
    if let Some(store) = tasks::open()? {
        for room in store.rooms()? {
            let progress = room_progress(&store.read(&room.id, 0)?);
            let directory = tasks::binding(&store, &room.id)?;
            list.push(ListedRoom {
                room,
                progress,
                directory,
            });
        }
    }
    print_json(&list)
}

fn bind(args: &super::Args) -> Result<()> {
    let room = args.get("room");
    if room.trim().is_empty() {
        bail!("--room is required");
    }
    let directory = args.values.get("directory");
    let managed = args.switches.contains("managed");
    if managed == directory.is_some() || directory.is_some_and(|path| path.is_empty()) {
        bail!("provide either --directory <dir> or --managed");
    }
    let store = tasks::open()?.context("task list is empty")?;
    let id = store.resolve_room(room)?;
    let directory = match directory {
        Some(path) => std::env::current_dir()?.join(path),
        None => tasks::managed_directory(&store, &id)?,
    };
    let bound = tasks::bind(&store, &id, &directory)?;
    print_json(&serde_json::json!({ "id": id, "directory": bound }))
}

pub(super) fn in_catalog(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h") => {
            println!("{SCOPE_HELP}");
            return Ok(());
        }
        Some("room" | "role" | "send" | "read" | "tree" | "collab") => (),
        _ => bail!("{SCOPE_HELP}"),
    }
    let store = tasks::ensure()?;
    // The CLI is a single-use process; all existing handlers resolve their
    // Store from cwd. Child Agent launch directories remain independent.
    std::env::set_current_dir(store.root().parent().context("task Store has no parent")?)?;
    execute(args)
}
