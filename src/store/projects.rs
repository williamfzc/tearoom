//! Project lifecycle and ordered Bot membership. A Project owns its Tasks
//! and Record stream by foreign key, so deleting it ends them together.
use super::bots::resolve_bot_tx;
use super::Store;
use crate::core::{generate_id, valid_id, Project};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use std::fs;

/// The `projects` columns in the order `read_project` reads them.
const COLUMNS: &str = "id,number,title,created,direct_bot_id";

impl Store {
    pub fn create_project(&self, title: &str, bots: &[String]) -> Result<Project> {
        let title = title.trim();
        if title.is_empty() {
            bail!("project title is required");
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut members = Vec::new();
        for reference in bots {
            let bot = resolve_bot_tx(&tx, reference)?;
            if !members.contains(&bot.id) {
                members.push(bot.id);
            }
        }
        let mut id = generate_id(title, "project");
        while !valid_id(&id)
            || tx.query_row("SELECT COUNT(*) FROM projects WHERE id=?1", [&id], |r| {
                r.get::<_, i64>(0)
            })? != 0
        {
            id = generate_id(title, "project");
        }
        let number = next_counter(&tx, "project_number")?;
        let created = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO projects(id,number,title,created) VALUES(?1,?2,?3,?4)",
            params![id, number, title, created],
        )?;
        for (position, bot) in members.iter().enumerate() {
            tx.execute(
                "INSERT INTO project_bots(project_id,bot_id,position) VALUES(?1,?2,?3)",
                params![id, bot, position as i64],
            )?;
        }
        tx.commit()?;
        drop(conn);
        self.ensure_project_files_dir(&id)?;
        Ok(Project {
            id,
            number,
            title: title.to_owned(),
            bots: members,
            direct_bot_id: None,
            created,
        })
    }

    pub fn bot_direct_project(&self, bot_id: &str) -> Result<Option<String>> {
        let conn = self.conn()?;
        bot_direct_project_tx(&conn, bot_id)
    }

    pub fn get_project(&self, project_id: &str) -> Result<Option<Project>> {
        let conn = self.conn()?;
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM projects WHERE id=?1"),
            [project_id],
            read_project,
        )
        .optional()?
        .map(|project| with_members(&conn, project))
        .transpose()
    }

    pub fn resolve_project(&self, reference: &str) -> Result<Project> {
        let conn = self.conn()?;
        resolve_project_tx(&conn, reference)
    }

    pub fn list_projects(&self, bot: Option<&str>) -> Result<Vec<Project>> {
        let bot = bot
            .map(|reference| self.resolve_bot(reference))
            .transpose()?;
        let conn = self.conn()?;
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM projects
             WHERE direct_bot_id IS NULL
               AND (?1 IS NULL OR EXISTS(
                   SELECT 1 FROM project_bots WHERE project_id=projects.id AND bot_id=?1))
             ORDER BY number"
        ))?;
        let projects = statement
            .query_map(
                params![bot.as_ref().map(|bot| bot.id.as_str())],
                read_project,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        projects
            .into_iter()
            .map(|project| with_members(&conn, project))
            .collect()
    }

    pub fn list_all_projects(&self) -> Result<Vec<Project>> {
        let conn = self.conn()?;
        let mut s = conn.prepare(&format!("SELECT {COLUMNS} FROM projects ORDER BY number"))?;
        let rows = s
            .query_map([], read_project)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(s);
        rows.into_iter().map(|p| with_members(&conn, p)).collect()
    }

    /// Edit the title and optional Bot membership. Direct Projects keep their
    /// sole Bot; user Projects may stay empty.
    pub fn update_project(
        &self,
        project_ref: &str,
        title: Option<&str>,
        add: &[String],
        remove: &[String],
    ) -> Result<Project> {
        let title = title.map(str::trim);
        if title.is_some_and(str::is_empty) {
            bail!("project title is required");
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut project = resolve_project_tx(&tx, project_ref)?;
        if project.direct_bot_id.is_some() && (!add.is_empty() || !remove.is_empty()) {
            bail!("cannot change Bot membership on a Bot's direct Project");
        }
        if let Some(title) = title {
            tx.execute(
                "UPDATE projects SET title=?1 WHERE id=?2",
                params![title, project.id],
            )?;
            project.title = title.to_owned();
        }
        for reference in add {
            let bot = resolve_bot_tx(&tx, reference)?;
            let next: i64 = tx.query_row(
                "SELECT COALESCE(MAX(position),-1)+1 FROM project_bots WHERE project_id=?1",
                [&project.id],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO project_bots(project_id,bot_id,position) VALUES(?1,?2,?3)",
                params![project.id, bot.id, next],
            )?;
        }
        for reference in remove {
            let bot = resolve_bot_tx(&tx, reference)?;
            if !project.bots.contains(&bot.id) {
                bail!("Bot {:?} is not on Project {:?}", bot.name, project.title);
            }
            tx.execute(
                "DELETE FROM project_bots WHERE project_id=?1 AND bot_id=?2",
                params![project.id, bot.id],
            )?;
        }
        let project = resolve_project_tx(&tx, &project.id)?;
        tx.commit()?;
        Ok(project)
    }

    /// Delete a Project with its Tasks, Records, mailbox rows, and wake runs
    /// (foreign keys cascade) and with every files directory it owned.
    pub fn delete_project(&self, project_ref: &str) -> Result<Project> {
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project = resolve_project_tx(&tx, project_ref)?;
        if project.direct_bot_id.is_some() {
            bail!("cannot delete a Bot's direct chat directly; delete the Bot instead");
        }
        let mut statement = tx.prepare("SELECT id FROM tasks WHERE project_id=?1")?;
        let tasks = statement
            .query_map([&project.id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        tx.execute("DELETE FROM projects WHERE id=?1", [&project.id])?;
        tx.commit()?;
        drop(conn);
        let root = self.root();
        for dir in std::iter::once(root.join("projects").join(&project.id))
            .chain(tasks.iter().map(|task| root.join("tasks").join(task)))
        {
            if dir.exists() {
                fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
            }
        }
        Ok(project)
    }

    pub fn ensure_project_files_dir(&self, id: &str) -> Result<()> {
        Store::ensure_dir(&self.project_files_dir(id))
    }
}

/// Look up a Bot's implicit Direct Project inside an active SQLite transaction.
pub(super) fn bot_direct_project_tx(
    conn: &rusqlite::Connection,
    bot_id: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM projects WHERE direct_bot_id=?1",
            [bot_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Resolve a Project by id, `#number`, or unique title.
pub(crate) fn resolve_project_tx(conn: &rusqlite::Connection, reference: &str) -> Result<Project> {
    let key = reference.trim().trim_start_matches('#');
    let by_key = || {
        conn.query_row(
            &format!(
                "SELECT {COLUMNS} FROM projects
                 WHERE id=?1 OR (number > 0 AND CAST(number AS TEXT)=?1)"
            ),
            [key],
            read_project,
        )
    };
    let project = match by_key().optional()? {
        Some(project) => project,
        None => {
            let titles: i64 = conn.query_row(
                "SELECT COUNT(*) FROM projects WHERE title=?1 AND direct_bot_id IS NULL",
                [reference.trim()],
                |r| r.get(0),
            )?;
            if titles > 1 {
                bail!(
                    "project title {:?} is ambiguous; use its id or #number",
                    reference.trim()
                );
            }
            conn.query_row(
                &format!("SELECT {COLUMNS} FROM projects WHERE title=?1 AND direct_bot_id IS NULL"),
                [reference.trim()],
                read_project,
            )
            .optional()?
            .with_context(|| format!("unknown project {reference:?}"))?
        }
    };
    with_members(conn, project)
}

/// The next value of a workspace-monotonic counter; numbers are never reused.
pub(super) fn next_counter(tx: &Transaction<'_>, name: &str) -> Result<u64> {
    tx.execute(
        "INSERT INTO counters(name,value) VALUES(?1,1)
         ON CONFLICT(name) DO UPDATE SET value=value+1",
        [name],
    )?;
    Ok(
        tx.query_row("SELECT value FROM counters WHERE name=?1", [name], |r| {
            r.get::<_, i64>(0)
        })? as u64,
    )
}

fn with_members(conn: &rusqlite::Connection, mut project: Project) -> Result<Project> {
    project.bots = members(conn, &project.id)?;
    Ok(project)
}

fn read_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    let number = u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0);
    Ok(Project {
        id: row.get(0)?,
        number,
        title: row.get(2)?,
        bots: Vec::new(),
        direct_bot_id: row.get(4)?,
        created: row.get(3)?,
    })
}

fn members(conn: &rusqlite::Connection, project_id: &str) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare("SELECT bot_id FROM project_bots WHERE project_id=?1 ORDER BY position")?;
    let members = statement
        .query_map([project_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    Ok(members)
}
