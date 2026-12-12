//! Task card and active-Wake projections for `workspace_snapshot`.
//! Keeps `dashboard.rs` focused on workspace-level Bot and Project assembly.
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tearoom::collab::needs::{task_reasons, TaskThreads};
use tearoom::collab::wake_records::project_open_wakes;
use tearoom::core::{Bot, Project, Record, Task, Worker};
use tearoom::store::wake_rows::WakeRunRow;
use tearoom::store::Store;

pub(super) fn task_card(
    store: &Store,
    task: &Task,
    workers: &[Worker],
    records: &[Record],
    asks: &[Value],
    threads: TaskThreads<'_>,
    panels: (&BTreeMap<String, String>, &BTreeMap<String, String>),
) -> Value {
    let (states, activities) = panels;
    let own = workers
        .iter()
        .filter(|w| w.task_id == task.id)
        .cloned()
        .collect::<Vec<_>>();
    let workspace_dir = store.task_workspace_dir(task);
    let workspace_branch = tearoom::store::task_workspace::git_branch(&workspace_dir);
    let active = own.iter().filter(|w| w.state.active()).count();
    let open_asks = if task.status.is_closed() {
        &[][..]
    } else {
        asks
    };
    let needs_you = if task.status.is_closed() {
        Vec::new()
    } else {
        task_reasons(open_asks, &own, threads, |panel| {
            states.get(panel).map(String::as_str)
        })
    };
    json!({
        "id": task.id, "number": task.number, "projectId": task.project_id,
        "title": task.title, "description": task.description, "status": task.status,
        "statusNote": task.status_note, "workspace": task.workspace,
        "workspaceDir": workspace_dir, "workspaceBranch": workspace_branch,
        "tags": task.tags, "assignees": task.assignees, "openAsks": open_asks,
        "created": task.created, "updated": task.updated,
        "filesDir": store.task_files_dir(&task.id),
        "joinRecipe": tearoom::collab::task_join_recipe(store.root(), task.number, &task.id),
        "workers": {
            "active": active, "settled": own.len() - active,
            "pending": own.iter().filter(|w| w.state.as_str() == "pending").count(),
            "launching": own.iter().filter(|w| w.state.as_str() == "launching").count(),
            "running": own.iter().filter(|w| w.state.as_str() == "running").count(),
        },
        "botThreads": {"working": working_panel_count(threads, states)},
        "latestActivity": latest_task_activity(&own, records, activities),
        "needsYou": needs_you,
    })
}

/// Panels observed as `working`; unknown panels count as silent (same rule as `Needs you`).
fn working_panel_count(threads: TaskThreads<'_>, states: &BTreeMap<String, String>) -> usize {
    threads
        .panels
        .iter()
        .filter(|(_, _, p)| states.get(p).is_some_and(|s| s == "working"))
        .count()
}

fn latest_task_activity(
    workers: &[Worker],
    records: &[Record],
    activities: &BTreeMap<String, String>,
) -> Value {
    if let Some(w) = workers.iter().rev().find(|w| w.state.active()) {
        let agent = w
            .command
            .first()
            .and_then(|c| std::path::Path::new(c).file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("worker");
        let text = activities.get(&w.panel).cloned().unwrap_or_default();
        return json!({
            "kind": "worker_active", "agent": agent, "text": text,
            "startedMs": w.started_ms, "state": w.state,
        });
    }
    let Some(rec) = records.last() else {
        return Value::Null;
    };
    let val = serde_json::from_str::<Value>(rec.content.get()).unwrap_or(Value::Null);
    let kind = val["type"].as_str().unwrap_or("note");
    let raw = match kind {
        "worker_done" => val["text"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Worker {}", val["ending"].as_str().unwrap_or("settled"))),
        "worker_spawn" => val["prompt"].as_str().unwrap_or("").to_owned(),
        "task_created" => format!("Created {}", val["title"].as_str().unwrap_or("")),
        _ => val["text"].as_str().unwrap_or("").to_owned(),
    };
    let first_line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    json!({"kind": kind, "author": rec.author, "text": first_line, "at": rec.at})
}

pub(super) fn running_wakes_json(
    store: &Store,
    bots: &[Bot],
    projects: &[Project],
    bot_direct_ids: &BTreeMap<String, String>,
) -> Result<Vec<Value>> {
    let active: Vec<WakeRunRow> = store
        .list_wake_runs(None)?
        .into_iter()
        .filter(|row| row.finished_ms.is_none())
        .collect();
    if active.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_project: BTreeMap<String, Vec<WakeRunRow>> = BTreeMap::new();
    for row in active {
        by_project
            .entry(row.project_id.clone())
            .or_default()
            .push(row);
    }
    let mut entries = Vec::new();
    for (pid, rows) in by_project {
        let records = store.read_project(&pid, 0, None)?;
        let open_wakes = project_open_wakes(&records);
        let (project_title, bot_id) = resolve_wake_owner(&pid, bots, projects, bot_direct_ids);
        for row in rows {
            let wake = open_wakes.iter().find(|w| w.seq == row.wake_seq);
            let text = wake
                .map(|w| w.text.as_str())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or("Scheduled wake");
            let kind = if wake.is_some_and(|w| w.clause.worker.is_some()) {
                "worker"
            } else {
                "command"
            };
            entries.push((
                row.started_ms,
                row.project_id.clone(),
                row.wake_seq,
                json!({
                    "projectId": row.project_id,
                    "projectTitle": project_title,
                    "botId": bot_id,
                    "taskId": wake.and_then(|w| w.clause.task.clone()),
                    "seq": row.wake_seq,
                    "occurrence": row.occurrence,
                    "name": row.name,
                    "text": text,
                    "startedMs": row.started_ms,
                    "kind": kind,
                }),
            ));
        }
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    Ok(entries.into_iter().map(|(_, _, _, value)| value).collect())
}

fn resolve_wake_owner(
    project_id: &str,
    bots: &[Bot],
    projects: &[Project],
    bot_direct_ids: &BTreeMap<String, String>,
) -> (String, Option<String>) {
    if let Some(project) = projects.iter().find(|p| p.id == project_id) {
        return (project.title.clone(), None);
    }
    if let Some(bot_id) = bot_direct_ids.get(project_id) {
        let title = bots
            .iter()
            .find(|b| b.id == *bot_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| bot_id.clone());
        return (title, Some(bot_id.clone()));
    }
    (project_id.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_panel_count_reads_observed_working_states_only() {
        let panels = vec![
            ("t1".to_owned(), "b1".to_owned(), "p1".to_owned()),
            ("t1".to_owned(), "b2".to_owned(), "p2".to_owned()),
            ("t1".to_owned(), "b3".to_owned(), "p3".to_owned()),
        ];
        let states = BTreeMap::from([
            ("p1".to_owned(), "working".to_owned()),
            ("p2".to_owned(), "blocked".to_owned()),
        ]);
        let threads = TaskThreads {
            panels: &panels,
            mailboxes: &[],
        };
        assert_eq!(working_panel_count(threads, &states), 1);
    }
}
