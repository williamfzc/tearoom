//! Task lifecycle: indexed work items with tags and a per-Task artifact
//! directory. Status itself changes only through `task_status.rs`.
use super::bots::resolve_bot_tx;
use super::projects::{next_counter, resolve_project_tx};
use super::task_assignees::assignees;
use super::task_handoffs::append_task_created_tx;
use super::task_workspace::normalize_workspace;
use super::Store;
use crate::core::{generate_id, normalize_tag, valid_id, Task, TaskStatus, OWNER_AUTHOR};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, params_from_iter, OptionalExtension, Transaction, TransactionBehavior};

/// The `tasks` columns in the order `read_task` reads them.
const COLUMNS: &str =
    "id,number,project_id,title,description,status,status_note,waiting_wake_seq,workspace,created,updated";

impl Store {
    pub fn create_task(
        &self,
        project_ref: &str,
        title: &str,
        description: &str,
        tags: &[String],
    ) -> Result<Task> {
        self.create_task_with_author(project_ref, title, description, tags, &[], OWNER_AUTHOR)
    }

    /// Create a Task with initial assignees and commit its `task_created` (`e1`)
    /// Record in the same transaction.
    pub fn create_task_with_author(
        &self,
        project_ref: &str,
        title: &str,
        description: &str,
        tags: &[String],
        assign: &[String],
        author: &str,
    ) -> Result<Task> {
        self.create_task_with_handoff(
            project_ref,
            title,
            description,
            None,
            tags,
            assign,
            author,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_task_with_handoff(
        &self,
        project_ref: &str,
        title: &str,
        description: &str,
        workspace: Option<&str>,
        tags: &[String],
        assign: &[String],
        author: &str,
        handoff: bool,
    ) -> Result<Task> {
        let title = title.trim();
        if title.is_empty() {
            bail!("task title is required");
        }
        let workspace = workspace.map(normalize_workspace).transpose()?.flatten();
        let tags = tags
            .iter()
            .map(|tag| normalize_tag(tag))
            .collect::<Result<Vec<_>>>()?;
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project = resolve_project_tx(&tx, project_ref)?;
        let mut id = generate_id(title, "task");
        while !valid_id(&id) || taken(&tx, "SELECT COUNT(*) FROM tasks WHERE id=?1", &id)? {
            id = generate_id(title, "task");
        }
        let number = next_counter(&tx, "task_number")?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO tasks(id,number,project_id,title,description,status,workspace,created,updated)
             VALUES(?1,?2,?3,?4,?5,'todo',?6,?7,?7)",
            params![id, number, project.id, title, description, workspace, now],
        )?;
        for tag in &tags {
            tx.execute(
                "INSERT INTO task_tags(task_id,tag) VALUES(?1,?2)",
                params![id, tag],
            )?;
        }
        for reference in assign {
            let bot = resolve_bot_tx(&tx, reference)?;
            tx.execute(
                "INSERT OR IGNORE INTO task_assignees(task_id,bot_id,created) VALUES(?1,?2,?3)",
                params![id, bot.id, now],
            )?;
        }
        let task = resolve_task_tx(&tx, &id)?;
        append_task_created_tx(&tx, &task, author, handoff)?;
        tx.commit()?;
        drop(conn);
        self.ensure_task_files_dir(&id)?;
        Ok(task)
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>> {
        let conn = self.conn()?;
        let task = conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM tasks WHERE id=?1"),
                [id],
                read_task,
            )
            .optional()?;
        task.map(|task| with_tags(&conn, task)).transpose()
    }

    pub fn resolve_task(&self, reference: &str) -> Result<Task> {
        let conn = self.conn()?;
        resolve_task_tx(&conn, reference)
    }

    pub fn list_tasks(
        &self,
        project: Option<&str>,
        status: Option<TaskStatus>,
    ) -> Result<Vec<Task>> {
        let project = project
            .map(|reference| self.resolve_project(reference))
            .transpose()?
            .map(|project| project.id);
        let conn = self.conn()?;
        let (predicate, values) = match (project.as_deref(), status.map(TaskStatus::as_str)) {
            (Some(project), Some(status)) => (
                " WHERE project_id=?1 AND status=?2",
                [Some(project), Some(status)],
            ),
            (Some(project), None) => (" WHERE project_id=?1", [Some(project), None]),
            (None, Some(status)) => (" WHERE status=?1", [Some(status), None]),
            (None, None) => ("", [None, None]),
        };
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM tasks{predicate} ORDER BY number"
        ))?;
        let tasks = statement
            .query_map(params_from_iter(values.into_iter().flatten()), read_task)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        tasks
            .into_iter()
            .map(|task| with_tags(&conn, task))
            .collect()
    }

    pub fn update_task_text(
        &self,
        task_ref: &str,
        title: Option<&str>,
        description: Option<&str>,
    ) -> Result<Task> {
        self.update_task(
            task_ref,
            title,
            description,
            &[],
            &[],
            &[],
            &[],
            OWNER_AUTHOR,
        )
    }

    pub fn update_task_tags(
        &self,
        task_ref: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<Task> {
        self.update_task(task_ref, None, None, add, remove, &[], &[], OWNER_AUTHOR)
    }

    /// Delete a Task with its Records, Workers, and files. A Worker that
    /// still holds a terminal is never orphaned: stop it or close the Task
    /// first, and the next service tick cleans it up.
    pub fn delete_task(&self, task_ref: &str) -> Result<Task> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = resolve_task_tx(&tx, task_ref)?;
        let live: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM workers WHERE task_id=?1
                           AND (state IN ('pending','launching','running') OR cleaned_up=0))",
            [&task.id],
            |r| r.get(0),
        )?;
        if live {
            bail!(
                "Task {:?} still has Workers holding terminals; stop them or close the Task first",
                task.id
            );
        }
        tx.execute("DELETE FROM tasks WHERE id=?1", [&task.id])?;
        tx.commit()?;
        drop(conn);
        let dir = self.root().join("tasks").join(&task.id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
        }
        Ok(task)
    }

    pub fn ensure_task_files_dir(&self, id: &str) -> Result<()> {
        Store::ensure_dir(&self.task_files_dir(id))
    }
}

/// Resolve a Task by id, `#number`, or unique title.
pub(crate) fn resolve_task_tx(conn: &rusqlite::Connection, reference: &str) -> Result<Task> {
    let key = reference.trim().trim_start_matches('#');
    let by_key = || {
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM tasks WHERE id=?1 OR CAST(number AS TEXT)=?1"),
            [key],
            read_task,
        )
    };
    let task = match by_key().optional()? {
        Some(task) => task,
        None => {
            let titles = title_counts(conn, "tasks", reference.trim())?;
            if titles > 1 {
                bail!(
                    "task title {:?} is ambiguous; use its id or #number",
                    reference.trim()
                );
            }
            conn.query_row(
                &format!("SELECT {COLUMNS} FROM tasks WHERE title=?1"),
                [reference.trim()],
                read_task,
            )
            .optional()?
            .with_context(|| format!("unknown task {reference:?}"))?
        }
    };
    with_tags(conn, task)
}

fn taken(tx: &Transaction<'_>, sql: &str, id: &str) -> Result<bool> {
    Ok(tx.query_row(sql, [id], |r| r.get::<_, i64>(0))? != 0)
}

fn title_counts(conn: &rusqlite::Connection, table: &str, title: &str) -> Result<i64> {
    Ok(conn.query_row(
        &format!("SELECT COUNT(*) FROM {table} WHERE title=?1"),
        [title],
        |r| r.get(0),
    )?)
}

fn with_tags(conn: &rusqlite::Connection, mut task: Task) -> Result<Task> {
    task.tags = tags(conn, &task.id)?;
    task.assignees = assignees(conn, &task.id)?;
    Ok(task)
}

fn read_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        number: row.get::<_, i64>(1)? as u64,
        project_id: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        status: TaskStatus::parse(&row.get::<_, String>(5)?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, e.into())
        })?,
        status_note: row.get(6)?,
        waiting_wake_seq: row.get::<_, Option<i64>>(7)?.map(|seq| seq as u64),
        workspace: row.get(8)?,
        tags: Vec::new(),
        assignees: Vec::new(),
        created: row.get(9)?,
        updated: row.get(10)?,
    })
}

fn tags(conn: &rusqlite::Connection, id: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT tag FROM task_tags WHERE task_id=?1 ORDER BY tag")?;
    let tags = statement
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    Ok(tags)
}
