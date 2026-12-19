//! Bot, Task card, and active-Wake projections for `workspace_snapshot`.
//! Keeps `dashboard.rs` focused on workspace-level assembly.
use crate::collab::needs::{task_reasons, TaskThreads};
use crate::collab::wake_records::project_open_wakes;
use crate::collab::{panel_name, project_open_asks};
use crate::core::{Bot, Project, Record, Task, Worker};
use crate::store::wake_rows::WakeRunRow;
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) fn bot_card(
    store: &Store,
    b: &Bot,
    members: usize,
    active: usize,
    panels: (&BTreeMap<String, String>, &BTreeMap<String, String>),
    direct_ids: &mut BTreeMap<String, String>,
) -> Result<Value> {
    let direct_id = store.bot_direct_project(&b.id).ok().flatten();
    let sides = store.list_bot_side_projects(&b.id)?;
    let mut threads = Vec::with_capacity(1 + sides.len());
    let mut open_asks = Vec::new();
    let mut unread: u64 = 0;
    let mut attention = String::new();
    let mut status: Option<String> = None;
    let mut activity: Option<String> = None;
    let mut last_activity_at: Option<String> = None;
    let mut best_rank: u8 = 0;
    let mut inspect = |pid: &str, title: &str, kind: &str, created: &str| -> Result<()> {
        direct_ids.insert(pid.to_owned(), b.id.clone());
        let mailbox = store
            .bot_mailboxes(Some(pid))
            .ok()
            .and_then(|rows| rows.into_iter().find(|row| row.bot_id == b.id));
        let panel = panel_name(store.root(), pid, &b.id).ok();
        let records = store.read_project(pid, 0, None)?;
        if let Some(at) = records.last().map(|r| r.at.as_str()) {
            if last_activity_at.as_deref().is_none_or(|cur| at > cur) {
                last_activity_at = Some(at.to_owned());
            }
        }
        let asks = project_open_asks(&records);
        let st = panel.as_deref().and_then(|p| panels.0.get(p).cloned());
        let act = panel.as_deref().and_then(|p| panels.1.get(p).cloned());
        let u = mailbox.as_ref().map_or(0, |m| m.unread);
        let att = mailbox.as_ref().map_or("", |m| m.attention.as_str());
        threads.push(json!({
            "id": pid, "title": title, "kind": kind, "live": st.is_some(),
            "status": st, "activity": act, "unread": u, "attention": att,
            "openAskCount": asks.len(), "recordCount": records.len(), "created": created,
        }));
        open_asks.extend(asks);
        unread += u;
        if attention.is_empty() && !att.is_empty() {
            attention = att.to_owned();
        }
        let rank = match st.as_deref() {
            Some("blocked" | "error") => 3,
            Some("working") => 2,
            _ if kind == "main" => 1,
            _ => 0,
        };
        if rank > best_rank {
            best_rank = rank;
            status = st;
            activity = act;
        }
        Ok(())
    };
    if let Some(ref did) = direct_id {
        let created = store
            .get_project(did)?
            .map(|p| p.created)
            .unwrap_or_else(|| b.created.clone());
        inspect(did, "Main", "main", &created)?;
    }
    for side in &sides {
        inspect(&side.id, &side.title, "side", &side.created)?;
    }
    Ok(json!({
        "id": b.id, "name": b.name, "command": b.command, "home": store.bot_home_dir(&b.id),
        "projectCount": members, "activeCount": active, "directProjectId": direct_id,
        "threads": threads, "openAskCount": open_asks.len(), "openAsks": open_asks,
        "unread": unread, "attention": attention, "status": status, "activity": activity,
        "lastActivityAt": last_activity_at,
    }))
}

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
    let workspace_branch = crate::store::task_workspace::git_branch(&workspace_dir);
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
        "joinRecipe": crate::collab::task_join_recipe(store.root(), task.number, &task.id),
        "workers": {
            "active": active, "settled": own.len() - active,
            "pending": own.iter().filter(|w| w.state.as_str() == "pending").count(),
            "launching": own.iter().filter(|w| w.state.as_str() == "launching").count(),
            "running": own.iter().filter(|w| w.state.as_str() == "running").count(),
        },
        "latestActivity": latest_task_activity(&own, records, activities),
        "needsYou": needs_you,
    })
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
    fn task_card_omits_legacy_bot_threads_under_model_b() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Builder", &["/bin/true".into()]).unwrap();
        let project = store
            .create_project("Board", std::slice::from_ref(&bot.id))
            .unwrap();
        let task = store
            .create_task(&project.id, "Check progress", "", &[])
            .unwrap();
        let states = BTreeMap::new();
        let activities = BTreeMap::new();
        let card = task_card(
            &store,
            &task,
            &[],
            &[],
            &[],
            TaskThreads::default(),
            (&states, &activities),
        );
        assert!(card.get("botThreads").is_none());
    }
}
