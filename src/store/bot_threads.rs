//! Bot side-session Projects (`side_bot_id`): isolated conversational threads
//! owned by one Bot that reuse Project Records, `bot_inbox`, and `hc` panels
//! without appearing in the user's top-level Project list.
use super::bots::resolve_bot_tx;
use super::projects::{read_project, with_members, COLUMNS};
use super::Store;
use crate::core::{generate_id, valid_id, Project};
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, TransactionBehavior};

impl Store {
    pub fn bot_direct_project(&self, bot_id: &str) -> Result<Option<String>> {
        let conn = self.conn()?;
        bot_direct_project_tx(&conn, bot_id)
    }

    /// Create a new side-session Project owned by `bot_ref` with its sole Bot
    /// membership and files directory.
    pub fn create_bot_side_project(&self, bot_ref: &str, title: Option<&str>) -> Result<Project> {
        let requested = match title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    bail!("side session title cannot be empty");
                }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let bot = resolve_bot_tx(&tx, bot_ref)?;
        let title = match requested {
            Some(name) => name,
            None => next_side_title(&tx, &bot.id)?,
        };
        let seed = format!("{}-side", bot.name);
        let mut id = generate_id(&seed, "side");
        while !valid_id(&id)
            || tx.query_row("SELECT COUNT(*) FROM projects WHERE id=?1", [&id], |r| {
                r.get::<_, i64>(0)
            })? != 0
        {
            id = generate_id(&seed, "side");
        }
        tx.execute(
            "INSERT INTO counters(name,value) VALUES('direct_project_number',-1)
             ON CONFLICT(name) DO UPDATE SET value=value-1",
            [],
        )?;
        let number: i64 = tx.query_row(
            "SELECT value FROM counters WHERE name='direct_project_number'",
            [],
            |r| r.get(0),
        )?;
        let created = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO projects(id,number,title,created,side_bot_id) VALUES(?1,?2,?3,?4,?5)",
            params![id, number, title, created, bot.id],
        )?;
        tx.execute(
            "INSERT INTO project_bots(project_id,bot_id,position) VALUES(?1,?2,0)",
            params![id, bot.id],
        )?;
        tx.commit()?;
        drop(conn);
        self.ensure_project_files_dir(&id)?;
        Ok(Project {
            id,
            number: 0,
            title,
            description: String::new(),
            bots: vec![bot.id.clone()],
            direct_bot_id: None,
            side_bot_id: Some(bot.id),
            created,
        })
    }

    /// List all side-session Projects owned by `bot_id` in creation order.
    pub fn list_bot_side_projects(&self, bot_id: &str) -> Result<Vec<Project>> {
        let conn = self.conn()?;
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM projects
             WHERE side_bot_id=?1
             ORDER BY created ASC, number DESC"
        ))?;
        let rows = statement
            .query_map([bot_id], read_project)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        rows.into_iter()
            .map(|project| with_members(&conn, project))
            .collect()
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

fn next_side_title(conn: &rusqlite::Connection, bot_id: &str) -> Result<String> {
    let mut stmt = conn.prepare("SELECT title FROM projects WHERE side_bot_id=?1")?;
    let existing = stmt
        .query_map([bot_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut n = existing.len() + 1;
    loop {
        let candidate = format!("Side {n}");
        if !existing.iter().any(|t| t == &candidate) {
            return Ok(candidate);
        }
        n += 1;
    }
}
