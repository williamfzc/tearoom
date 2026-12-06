//! Format-6 Task commands: indexed work items, status transitions, and Records.
use super::views::{task_row, task_summary, Live, OpenAsks};
use super::{author, open_store, parse, print_json, refuse_worker, require};
use crate::collab::task_open_asks;
use crate::core::{TaskStatus, OWNER_AUTHOR};
use anyhow::{bail, Result};
use serde_json::json;

pub(super) fn task_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom task <create|update|status|list|show|delete|note|read>")
    };
    match action.as_str() {
        "create" => create(rest),
        "update" => update(rest),
        "status" => status(rest),
        "list" => list(rest),
        "show" => show(rest),
        "delete" => delete(rest),
        "note" => super::task_write::note(rest),
        "read" => read(rest),
        _ => bail!("unknown task command {action:?}"),
    }
}

fn create(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &["project", "title", "description", "tag", "assign", "as"],
        &[],
    )?;
    if a.help("Usage: tearoom task create --project <project> --title <title> [--description <text>] [--tag <tag>...] [--assign <bot>...] [--as <author>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("create Tasks")?;
    require(a.get("project"), "--project")?;
    require(a.get("title"), "--title")?;
    let store = open_store()?;
    let tags = a.repeated.get("tag").cloned().unwrap_or_default();
    let mut assign = a.repeated.get("assign").cloned().unwrap_or_default();
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    if actor != OWNER_AUTHOR && !assign.contains(&actor) {
        assign.push(actor);
    }
    let mut task = store.create_task(
        a.get("project"),
        a.get("title"),
        a.get("description"),
        &tags,
    )?;
    if !assign.is_empty() {
        task = store.update_task_assignees(&task.id, &assign, &[])?;
    }
    print_json(&task)
}

fn update(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &[
            "task",
            "title",
            "description",
            "add-tag",
            "remove-tag",
            "assign",
            "unassign",
        ],
        &[],
    )?;
    if a.help("Usage: tearoom task update --task <task> [--title <title>] [--description <text>] [--add-tag <tag>...] [--remove-tag <tag>...] [--assign <bot>...] [--unassign <bot>...]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("update Tasks")?;
    require(a.get("task"), "--task")?;
    let store = open_store()?;
    let task = store.resolve_task(a.get("task"))?;
    if let Some(title) = a.values.get("title") {
        if title.trim().is_empty() {
            bail!("--title cannot be empty")
        }
        store.update_task_text(
            &task.id,
            Some(title),
            a.values.get("description").map(String::as_str),
        )?;
    } else if let Some(description) = a.values.get("description") {
        store.update_task_text(&task.id, None, Some(description))?;
    }
    let add = a.repeated.get("add-tag").cloned().unwrap_or_default();
    let remove = a.repeated.get("remove-tag").cloned().unwrap_or_default();
    if !add.is_empty() || !remove.is_empty() {
        store.update_task_tags(&task.id, &add, &remove)?;
    }
    let assign = a.repeated.get("assign").cloned().unwrap_or_default();
    let unassign = a.repeated.get("unassign").cloned().unwrap_or_default();
    print_json(&store.update_task_assignees(&task.id, &assign, &unassign)?)
}

fn status(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task", "set", "text", "as", "idempotency-key"], &[])?;
    if a.help(
        "Usage: tearoom task status --task <task> --set <status> --text <reason> [--as <author>] [--idempotency-key <key>]",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("mutate Task status")?;
    require(a.get("task"), "--task")?;
    let status = if a.get("set") == "reopened" {
        TaskStatus::InProgress
    } else {
        TaskStatus::parse(a.get("set"))?
    };
    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    let out = store.transition_task(
        a.get("task"),
        status,
        a.get("text"),
        &actor,
        a.get("idempotency-key"),
    )?;
    print_json(&out)
}

fn list(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "status", "tag", "query"], &[])?;
    if a.help("Usage: tearoom task list [--project <project>] [--status <status>] [--tag <tag>...] [--query <text>]") {
        return Ok(());
    }
    a.no_positional()?;
    let needs_filter = a.get("status") == "needs_you";
    let status = if a.get("status").is_empty() || needs_filter {
        None
    } else {
        Some(TaskStatus::parse(a.get("status"))?)
    };
    let store = open_store()?;
    let projects = store.list_projects(None)?;
    let asks = OpenAsks::load(&store, &projects)?;
    let all_workers = store.list_workers(None)?;
    let rows = store.list_tasks(
        (!a.get("project").is_empty()).then_some(a.get("project")),
        status,
    )?;
    let tags = a.repeated.get("tag").cloned().unwrap_or_default();
    let query = a.get("query").to_ascii_lowercase();
    for task in rows {
        let task_workers: Vec<_> = all_workers
            .iter()
            .filter(|w| w.task_id == task.id)
            .cloned()
            .collect();
        let mut combined_asks = asks.for_project(&task.project_id).to_vec();
        combined_asks.extend(task_open_asks(&store.read_task(&task.id, 0, None)?));
        let row = task_row(&task, &combined_asks, &task_workers)?;
        let needs = row["needsYou"]
            .as_array()
            .is_some_and(|items| !items.is_empty());
        if needs_filter && !needs {
            continue;
        }
        if !tags.is_empty() && !tags.iter().all(|tag| task.tags.contains(tag)) {
            continue;
        }
        if !query.is_empty()
            && !task.title.to_ascii_lowercase().contains(&query)
            && !task.description.to_ascii_lowercase().contains(&query)
            && !task.status_note.to_ascii_lowercase().contains(&query)
            && !format!("#{}", task.number).contains(&query)
        {
            continue;
        }
        print_json(&row)?;
    }
    Ok(())
}

fn show(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task"], &["observe"])?;
    if a.help("Usage: tearoom task show --task <task> [--observe]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("task"), "--task")?;
    let store = open_store()?;
    let t = store.resolve_task(a.get("task"))?;
    let live = if a.switches.contains("observe") {
        Live::observe(&store)?
    } else {
        Live::off()
    };
    print_json(&task_summary(&store, &t, &live)?)
}

fn delete(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task"], &["confirm"])?;
    if a.help("Usage: tearoom task delete --task <task> [--confirm]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("delete Tasks")?;
    require(a.get("task"), "--task")?;
    if !a.switches.contains("confirm") {
        bail!("repeat with --confirm to delete Task")
    }
    let task = open_store()?.delete_task(a.get("task"))?;
    print_json(&json!({"id": task.id, "deleted": true}))
}

fn read(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["task", "after", "tail"], &[])?;
    if a.help("Usage: tearoom task read --task <task> [--after e<seq>] [--tail <n>]") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("task"), "--task")?;
    let after = super::parse_seq(a.get("after"))?;
    let tail = super::parse_tail(a.get("tail"))?;
    for row in open_store()?.read_task(a.get("task"), after, tail)? {
        print_json(&row)?;
    }
    Ok(())
}
