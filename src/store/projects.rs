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
pub(super) const COLUMNS: &str = "id,number,title,description,created,direct_bot_id,side_bot_id";

impl Store {
    pub fn create_project(&self, title: &str, bots: &[String]) -> Result<Project> {
        self.create_project_with_description(title, "", bots)
    }

    pub fn create_project_with_description(
        &self,
        title: &str,
        description: &str,
        bots: &[String],
    ) -> Result<Project> {
        let title = title.trim();
        if title.is_empty() {
            bail!("project title is required");
        }
        let description = description.trim();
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
            "INSERT INTO projects(id,number,title,description,created) VALUES(?1,?2,?3,?4,?5)",
            params![id, number, title, description, created],
        )?;
        for (pos, bot) in members.iter().enumerate() {
            tx.execute(
                "INSERT INTO project_bots(project_id,bot_id,position) VALUES(?1,?2,?3)",
                params![id, bot, pos as i64],
            )?;
        }
        tx.commit()?;
        drop(conn);
        self.ensure_project_files_dir(&id)?;
        Ok(Project {
            id,
            number,
            title: title.to_owned(),
            description: description.to_owned(),
            bots: members,
            direct_bot_id: None,
            side_bot_id: None,
            created,
        })
    }

    pub fn get_project(&self, project_id: &str) -> Result<Option<Project>> {
        let conn = self.conn()?;
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM projects WHERE id=?1"),
            [project_id],
            read_project,
        )
        .optional()?
        .map(|p| with_members(&conn, p))
        .transpose()
    }

    pub fn resolve_project(&self, reference: &str) -> Result<Project> {
        let conn = self.conn()?;
        resolve_project_tx(&conn, reference)
    }

    pub fn list_projects(&self, bot: Option<&str>) -> Result<Vec<Project>> {
        let bot = bot.map(|r| self.resolve_bot(r)).transpose()?;
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM projects
             WHERE direct_bot_id IS NULL AND side_bot_id IS NULL
               AND (?1 IS NULL OR EXISTS(SELECT 1 FROM project_bots WHERE project_id=projects.id AND bot_id=?1))
             ORDER BY number"
        ))?;
        let rows = stmt
            .query_map(params![bot.as_ref().map(|b| b.id.as_str())], read_project)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        rows.into_iter().map(|p| with_members(&conn, p)).collect()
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

    /// Edit the title and optional Bot membership. Direct and side-session Projects
    /// keep their sole Bot; user Projects may stay empty.
    pub fn update_project(
        &self,
        project_ref: &str,
        title: Option<&str>,
        add: &[String],
        remove: &[String],
    ) -> Result<Project> {
        self.update_project_with_description(project_ref, title, None, add, remove)
    }

    pub fn update_project_with_description(
        &self,
        project_ref: &str,
        title: Option<&str>,
        description: Option<&str>,
        add: &[String],
        remove: &[String],
    ) -> Result<Project> {
        let title = title.map(str::trim);
        if title.is_some_and(str::is_empty) {
            bail!("project title is required");
        }
        let description = description.map(str::trim);
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut project = resolve_project_tx(&tx, project_ref)?;
        if (project.direct_bot_id.is_some() || project.side_bot_id.is_some())
            && (!add.is_empty() || !remove.is_empty())
        {
            bail!("cannot change Bot membership on a Bot's direct or side session Project");
        }
        if let Some(title) = title {
            tx.execute(
                "UPDATE projects SET title=?1 WHERE id=?2",
                params![title, project.id],
            )?;
            project.title = title.to_owned();
        }
        if let Some(description) = description {
            tx.execute(
                "UPDATE projects SET description=?1 WHERE id=?2",
                params![description, project.id],
            )?;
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
    /// (foreign keys cascade) and with its entire directory and owned Task directories.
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
        for dir in std::iter::once(self.project_dir(&project.id))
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
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS} FROM projects
                 WHERE title=?1 AND direct_bot_id IS NULL AND side_bot_id IS NULL"
            ))?;
            let mut rows = stmt
                .query_map([reference.trim()], read_project)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if rows.len() > 1 {
                bail!(
                    "project title {:?} is ambiguous; use its id or #number",
                    reference.trim()
                );
            }
            rows.pop()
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

pub(super) fn with_members(conn: &rusqlite::Connection, mut project: Project) -> Result<Project> {
    project.bots = members(conn, &project.id)?;
    Ok(project)
}

pub(super) fn read_project(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        number: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        title: row.get(2)?,
        description: row.get(3)?,
        bots: Vec::new(),
        direct_bot_id: row.get(5)?,
        side_bot_id: row.get(6)?,
        created: row.get(4)?,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_side_projects_lifecycle_isolation_and_cascade() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Agy", &["pi".into()]).unwrap();
        let other = store.create_bot("Codex", &["codex".into()]).unwrap();
        let main_id = store.bot_direct_project(&bot.id).unwrap().unwrap();
        let user_project = store
            .create_project("Workspace", std::slice::from_ref(&bot.id))
            .unwrap();

        let side1 = store.create_bot_side_project(&bot.id, None).unwrap();
        assert_eq!(side1.title, "Side 1");
        assert_eq!(side1.direct_bot_id, None);
        assert_eq!(side1.side_bot_id.as_deref(), Some(bot.id.as_str()));
        assert_eq!(side1.bots, vec![bot.id.clone()]);
        assert!(store.project_files_dir(&side1.id).is_dir());

        let side2 = store
            .create_bot_side_project(&bot.id, Some("  Debug notes  "))
            .unwrap();
        assert_eq!(side2.title, "Debug notes");
        assert_eq!(side2.side_bot_id.as_deref(), Some(bot.id.as_str()));

        // list_projects excludes both direct and side projects.
        let listed = store.list_projects(None).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, user_project.id);
        let listed_for_bot = store.list_projects(Some(&bot.id)).unwrap();
        assert_eq!(listed_for_bot.len(), 1);
        assert_eq!(listed_for_bot[0].id, user_project.id);

        // bot_direct_project stays pinned to Main.
        assert_eq!(
            store.bot_direct_project(&bot.id).unwrap().as_deref(),
            Some(main_id.as_str())
        );

        // list_bot_side_projects returns side sessions in creation order.
        let sides = store.list_bot_side_projects(&bot.id).unwrap();
        assert_eq!(
            sides.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec![side1.id.as_str(), side2.id.as_str()]
        );

        // Side projects can be renamed while keeping their sole Bot immutable.
        let renamed = store
            .update_project(&side1.id, Some("Scratchpad"), &[], &[])
            .unwrap();
        assert_eq!(renamed.title, "Scratchpad");
        assert!(store
            .update_project(&side1.id, None, std::slice::from_ref(&other.id), &[])
            .is_err());
        assert!(store
            .update_project(&side1.id, None, &[], std::slice::from_ref(&bot.id))
            .is_err());

        // Main direct project still refuses direct deletion; side project deletes cleanly.
        assert!(store.delete_project(&main_id).is_err());
        let deleted = store.delete_project(&side1.id).unwrap();
        assert_eq!(deleted.id, side1.id);
        assert!(!store.root().join("projects").join(&side1.id).exists());
        assert_eq!(store.list_bot_side_projects(&bot.id).unwrap().len(), 1);

        // Removing the Bot from the user Project allows deleting the Bot even while
        // side sessions remain, cascading both Main and remaining Side sessions.
        store
            .update_project(&user_project.id, None, &[], std::slice::from_ref(&bot.id))
            .unwrap();
        store.delete_bot(&bot.id, true).unwrap();
        assert!(store.get_project(&main_id).unwrap().is_none());
        assert!(store.get_project(&side2.id).unwrap().is_none());
        assert!(!store.root().join("projects").join(&side2.id).exists());
    }

    #[test]
    fn existing_format6_store_migrates_side_bot_id_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Migrated", &["pi".into()]).unwrap();
        drop(store);

        // Simulate a pre-side-tabs Format-6 database by dropping `side_bot_id`.
        let conn = rusqlite::Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_projects_side_bot;
             ALTER TABLE projects DROP COLUMN side_bot_id;",
        )
        .unwrap();
        drop(conn);

        let reopened = Store::open(dir.path()).unwrap();
        let side = reopened.create_bot_side_project(&bot.id, None).unwrap();
        assert_eq!(side.side_bot_id.as_deref(), Some(bot.id.as_str()));
        assert_eq!(reopened.list_bot_side_projects(&bot.id).unwrap().len(), 1);
    }

    #[test]
    fn existing_format6_store_migrates_project_description_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let existing = store.create_project("Legacy", &[]).unwrap();
        drop(store);

        // Simulate a pre-description Format-6 database by dropping `description`.
        let conn = rusqlite::Connection::open(dir.path().join("tearoom.sqlite")).unwrap();
        conn.execute_batch("ALTER TABLE projects DROP COLUMN description;")
            .unwrap();
        drop(conn);

        let reopened = Store::open(dir.path()).unwrap();
        let loaded = reopened.get_project(&existing.id).unwrap().unwrap();
        assert_eq!(loaded.description, "");
        let updated = reopened
            .update_project_with_description(&existing.id, None, Some("Core backend"), &[], &[])
            .unwrap();
        assert_eq!(updated.description, "Core backend");

        // Re-opening again is idempotent and preserves the stored description.
        drop(reopened);
        let again = Store::open(dir.path()).unwrap();
        assert_eq!(
            again
                .get_project(&existing.id)
                .unwrap()
                .unwrap()
                .description,
            "Core backend"
        );
    }

    #[test]
    fn project_description_create_update_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let plain = store.create_project("Plain", &[]).unwrap();
        assert_eq!(plain.description, "");

        let described = store
            .create_project_with_description("Web", "  Frontend and design system  ", &[])
            .unwrap();
        assert_eq!(described.description, "Frontend and design system");

        let renamed_only = store
            .update_project_with_description(&described.id, Some("Web UI"), None, &[], &[])
            .unwrap();
        assert_eq!(renamed_only.title, "Web UI");
        assert_eq!(renamed_only.description, "Frontend and design system");

        let cleared = store
            .update_project_with_description(&described.id, None, Some("   "), &[], &[])
            .unwrap();
        assert_eq!(cleared.description, "");

        let listed = store.list_projects(None).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].description, "");
        assert_eq!(listed[1].description, "");
    }
}
