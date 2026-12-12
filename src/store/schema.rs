//! Format-6 SQLite schema.  This is the sole owner of durable table shape.

pub const SCHEMA: &str = r#"
CREATE TABLE bots (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE,
  command_json TEXT NOT NULL, created TEXT NOT NULL);
CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
CREATE TABLE workspace_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL);
CREATE TABLE projects (id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE,
  title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  direct_bot_id TEXT NULL REFERENCES bots(id) ON DELETE CASCADE,
  side_bot_id TEXT NULL REFERENCES bots(id) ON DELETE CASCADE,
  created TEXT NOT NULL);
CREATE UNIQUE INDEX idx_projects_direct_bot ON projects(direct_bot_id) WHERE direct_bot_id IS NOT NULL;
CREATE INDEX idx_projects_side_bot ON projects(side_bot_id) WHERE side_bot_id IS NOT NULL;
CREATE TABLE project_bots (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE RESTRICT, position INTEGER NOT NULL,
  PRIMARY KEY (project_id, bot_id));
CREATE INDEX idx_project_bots_bot ON project_bots(bot_id);
CREATE TABLE tasks (id TEXT PRIMARY KEY, number INTEGER NOT NULL UNIQUE,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'todo' CHECK(status IN ('todo','in_progress','waiting','delivered','canceled')),
  status_note TEXT NOT NULL DEFAULT '', waiting_wake_seq INTEGER NULL,
  workspace TEXT NULL,
  created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE INDEX idx_tasks_project_status ON tasks(project_id, status);
CREATE TABLE task_tags (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  tag TEXT NOT NULL, PRIMARY KEY(task_id, tag));
CREATE INDEX idx_task_tags_tag ON task_tags(tag);
CREATE TABLE task_assignees (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, created TEXT NOT NULL,
  PRIMARY KEY(task_id, bot_id));
CREATE INDEX idx_task_assignees_bot ON task_assignees(bot_id);
CREATE TABLE project_records (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL, author TEXT NOT NULL, at TEXT NOT NULL, content TEXT NOT NULL,
  PRIMARY KEY(project_id, seq));
CREATE TABLE task_records (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL, author TEXT NOT NULL, at TEXT NOT NULL, content TEXT NOT NULL,
  PRIMARY KEY(task_id, seq));
CREATE TABLE idempotency (scope_type TEXT NOT NULL CHECK(scope_type IN ('project','task')),
  scope_id TEXT NOT NULL, author TEXT NOT NULL, key TEXT NOT NULL, fingerprint TEXT NOT NULL,
  seq INTEGER NOT NULL, PRIMARY KEY(scope_type, scope_id, author, key));
CREATE TABLE bot_inbox (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
  source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','worker_blocked','wake')),
  ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
  PRIMARY KEY(project_id, bot_id, inbox_seq), UNIQUE(project_id, bot_id, source_key));
CREATE INDEX idx_bot_inbox_unread ON bot_inbox(project_id, bot_id, inbox_seq) WHERE acked_at IS NULL;
CREATE TABLE bot_knocks (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, panel TEXT NOT NULL,
  in_flight INTEGER NOT NULL DEFAULT 0, last_knock_seq INTEGER NOT NULL DEFAULT 0,
  launch_fails INTEGER NOT NULL DEFAULT 0, knock_retries INTEGER NOT NULL DEFAULT 0,
  next_retry_ms INTEGER NOT NULL DEFAULT 0, attention TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(project_id, bot_id));
CREATE TABLE active_bot_panels (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL, PRIMARY KEY(project_id, bot_id));
CREATE TABLE task_bot_inbox (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
  source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','worker_blocked','wake')),
  ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
  PRIMARY KEY(task_id, bot_id, inbox_seq), UNIQUE(task_id, bot_id, source_key));
CREATE INDEX idx_task_bot_inbox_unread ON task_bot_inbox(task_id, bot_id, inbox_seq) WHERE acked_at IS NULL;
CREATE TABLE task_bot_knocks (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, panel TEXT NOT NULL,
  in_flight INTEGER NOT NULL DEFAULT 0, last_knock_seq INTEGER NOT NULL DEFAULT 0,
  launch_fails INTEGER NOT NULL DEFAULT 0, knock_retries INTEGER NOT NULL DEFAULT 0,
  next_retry_ms INTEGER NOT NULL DEFAULT 0, attention TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(task_id, bot_id));
CREATE TABLE active_task_bot_panels (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, PRIMARY KEY(task_id, bot_id));
CREATE TABLE workers (id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  caller_project_id TEXT NULL REFERENCES projects(id) ON DELETE SET NULL,
  caller_task_id TEXT NULL REFERENCES tasks(id) ON DELETE SET NULL, caller_bot_id TEXT NULL,
  command_json TEXT NOT NULL, cwd TEXT NOT NULL, panel TEXT NOT NULL, hc_address TEXT NULL,
  baseline_turn INTEGER NULL, state TEXT NOT NULL CHECK(state IN ('pending','launching','running','done','empty','failed','canceled','lost','unconfirmed')),
  stop_requested INTEGER NOT NULL DEFAULT 0, prompt_seq INTEGER NOT NULL, result_seq INTEGER NULL,
  diagnostic_tail TEXT NULL, exit_code INTEGER NULL, signal INTEGER NULL, error TEXT NOT NULL DEFAULT '',
  created TEXT NOT NULL, started_ms INTEGER NULL, finished_ms INTEGER NULL, cleaned_up INTEGER NOT NULL DEFAULT 0);
CREATE INDEX idx_workers_task_state ON workers(task_id, state);
CREATE INDEX idx_workers_active ON workers(state, cleaned_up) WHERE state IN ('pending','launching','running') OR cleaned_up = 0;
CREATE TABLE wake_runs (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  wake_seq INTEGER NOT NULL, occurrence INTEGER NOT NULL, name TEXT NOT NULL, started_ms INTEGER NOT NULL,
  finished_ms INTEGER NULL, exit_code INTEGER NULL, signal INTEGER NULL, timed_out INTEGER NOT NULL DEFAULT 0,
  settled TEXT NULL, refusal TEXT NULL, PRIMARY KEY(project_id, wake_seq, occurrence));
CREATE INDEX idx_wake_runs_unfinished ON wake_runs(project_id, wake_seq, occurrence)
  WHERE finished_ms IS NULL OR settled IS NULL;
CREATE TABLE wake_progress (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  wake_seq INTEGER NOT NULL, attempted INTEGER NOT NULL, PRIMARY KEY(project_id, wake_seq));
CREATE TABLE staged_messages (id TEXT PRIMARY KEY,
  scope_type TEXT NOT NULL CHECK(scope_type IN ('project','task')),
  scope_id TEXT NOT NULL, author TEXT NOT NULL, target_bots_json TEXT NOT NULL,
  content_json TEXT NOT NULL, position INTEGER NOT NULL, paused INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE INDEX idx_staged_messages_scope ON staged_messages(scope_type, scope_id, position);
"#;

/// Additive DDL applied to existing Format-6 databases on open.
pub(super) const ADDITIVE_EXTENSIONS_SQL: &str = r#"
CREATE UNIQUE INDEX IF NOT EXISTS idx_projects_direct_bot ON projects(direct_bot_id) WHERE direct_bot_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_projects_side_bot ON projects(side_bot_id) WHERE side_bot_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS task_assignees (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, created TEXT NOT NULL,
  PRIMARY KEY(task_id, bot_id));
CREATE INDEX IF NOT EXISTS idx_task_assignees_bot ON task_assignees(bot_id);
CREATE TABLE IF NOT EXISTS workspace_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL, updated_by TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS task_bot_inbox (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
  source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','wake')),
  ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
  PRIMARY KEY(task_id, bot_id, inbox_seq), UNIQUE(task_id, bot_id, source_key));
CREATE INDEX IF NOT EXISTS idx_task_bot_inbox_unread ON task_bot_inbox(task_id, bot_id, inbox_seq) WHERE acked_at IS NULL;
CREATE TABLE IF NOT EXISTS task_bot_knocks (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, panel TEXT NOT NULL,
  in_flight INTEGER NOT NULL DEFAULT 0, last_knock_seq INTEGER NOT NULL DEFAULT 0,
  launch_fails INTEGER NOT NULL DEFAULT 0, knock_retries INTEGER NOT NULL DEFAULT 0,
  next_retry_ms INTEGER NOT NULL DEFAULT 0, attention TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(task_id, bot_id));
CREATE TABLE IF NOT EXISTS active_task_bot_panels (task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, PRIMARY KEY(task_id, bot_id));
CREATE TABLE IF NOT EXISTS staged_messages (id TEXT PRIMARY KEY,
  scope_type TEXT NOT NULL CHECK(scope_type IN ('project','task')),
  scope_id TEXT NOT NULL, author TEXT NOT NULL, target_bots_json TEXT NOT NULL,
  content_json TEXT NOT NULL, position INTEGER NOT NULL, paused INTEGER NOT NULL DEFAULT 0,
  created TEXT NOT NULL, updated TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS idx_staged_messages_scope ON staged_messages(scope_type, scope_id, position);
"#;

/// True when an existing Format-6 `bot_inbox` table still lacks `'worker_blocked'`
/// in its `kind` CHECK constraint.
pub(super) fn needs_bot_inbox_kind_migration(conn: &rusqlite::Connection) -> anyhow::Result<bool> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='bot_inbox'",
            [],
            |r| r.get(0),
        )
        .ok();
    Ok(sql.is_some_and(|ddl| !ddl.contains("worker_blocked")))
}

/// Rebuild `bot_inbox` in place inside an existing transaction so `kind`
/// accepts `'worker_blocked'` while preserving all rows and indexes.
pub(super) fn migrate_bot_inbox_kind_tx(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(
        "CREATE TABLE bot_inbox_new (project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
           bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, inbox_seq INTEGER NOT NULL,
           source_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('message','worker_done','worker_blocked','wake')),
           ref_id TEXT NOT NULL, summary TEXT NOT NULL DEFAULT '', created TEXT NOT NULL, acked_at TEXT NULL,
           PRIMARY KEY(project_id, bot_id, inbox_seq), UNIQUE(project_id, bot_id, source_key));
         INSERT INTO bot_inbox_new (project_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created,acked_at)
           SELECT project_id,bot_id,inbox_seq,source_key,kind,ref_id,summary,created,acked_at FROM bot_inbox;
         DROP TABLE bot_inbox;
         ALTER TABLE bot_inbox_new RENAME TO bot_inbox;
         CREATE INDEX idx_bot_inbox_unread ON bot_inbox(project_id, bot_id, inbox_seq) WHERE acked_at IS NULL;",
    )?;
    Ok(())
}
