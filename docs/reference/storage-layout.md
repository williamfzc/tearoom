---
type: reference
title: Storage layout
description: Authoritative Format-6 single-workspace hybrid layout — tearoom.sqlite (WAL, user_version = 6) for Bots, Projects, Tasks, Workers, Records, and Wakes, plus plain files.
resource: src/store.rs
tags: [reference, storage, sqlite, migration]
timestamp: 2026-12-12
---

# Storage layout

This page is the sole owner of Tearoom's Format-6 on-disk workspace layout and
SQLite DDL. Persistence rules live in
[persistence.md](../architecture/persistence.md); implementation status lives
in [status.md](../architecture/status.md#format-6-cutover).

## Workspace layout (Format 6)

One per-user workspace root holds all durable state: `~/.tearoom` by default,
overridable via `TEAROOM_HOME`.

```text
~/.tearoom/                           (or $TEAROOM_HOME)
  tearoom.sqlite                      SQLite (WAL, user_version = 6)
  .serve-pairings.sqlite              Headless gateway invites and device grants, when used
  theme.toml                          Optional appearance/theme preset & token overrides
  bots/
    <bot_id>/
      SOUL.md                         owner-written identity, purpose, standing rules
      MEMORY.md                       Bot-owned durable cross-project facts
      memory/                         Bot-owned topic notes
      AGENTS.md                       Tearoom-generated cwd guide (replaced on update)
      CLAUDE.md                       Tearoom-generated cwd guide (replaced on update)
  projects/
    <project_id>/                     shared folder organized by the owner and Agents
      files/                          Project attachments and shared files
  tasks/
    <task_id>/
      files/                          task-scoped deliverables, logs, screenshots, walkthroughs
```

Runtime socket, admission lock, and bounded diagnostic log files (`service.log`,
rotated to `service.log.1`) for `tearoom-service` live outside the durable
workspace under `TEAROOM_SERVICE_DIR` (`XDG_STATE_HOME` derived).

## Database contract (`tearoom.sqlite`)

`tearoom.sqlite` runs with `journal_mode = WAL` (set once at creation),
`foreign_keys = ON`, `busy_timeout = 5000`, `synchronous = NORMAL`, and
`PRAGMA user_version = 6`.

- **Open and init gate:** `Store::open` refuses missing workspaces (exit 4)
  and applies idempotent additive Format-6 schema extensions (`workspace_settings`,
  `projects.description`, `projects.direct_bot_id`, `projects.side_bot_id`,
  `tasks.workspace`, `task_assignees`, `staged_messages`, `workers.caller_task_id`,
  legacy `task_bot_*` tables, and missing implicit direct Projects for existing
  Bots) without changing
  `PRAGMA user_version = 6`; `bot create` or `project create` initializes the
  workspace on first write (`0700` on Unix). Any retired format — Format-5
  `tearoom.sqlite` (`user_version = 5`), Format-4 `store.json`, legacy SQLite
  2/3, or unknown versions — is refused with exit 4 and zero in-place
  migration.
- **IDs & names:** `Bot.id`, `Project.id`, and `Task.id` are immutable
  `<ascii-slug>-<8hex>` tokens; `Worker.id` is `w-<8hex>`. `owner`, `tearoom`,
  and `all` are reserved. `Bot.name` is unique and disjoint from all `bots.id`.

```sql
CREATE TABLE bots (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,
    command_json TEXT NOT NULL, -- non-empty JSON string array
    created      TEXT NOT NULL
);

CREATE TABLE counters (
    name  TEXT    PRIMARY KEY, -- 'project_number', 'task_number'
    value INTEGER NOT NULL
);

CREATE TABLE workspace_settings (
    key        TEXT PRIMARY KEY, -- e.g. 'worker_policy', 'worker_cooldowns'
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT NOT NULL
);

CREATE TABLE projects (
    id            TEXT    PRIMARY KEY,
    number        INTEGER NOT NULL UNIQUE, -- workspace-monotonic (#1, #2, ...)
    title         TEXT    NOT NULL,
    description   TEXT    NOT NULL DEFAULT '',
    direct_bot_id TEXT    NULL UNIQUE REFERENCES bots(id) ON DELETE CASCADE,
    side_bot_id   TEXT    NULL REFERENCES bots(id) ON DELETE CASCADE,
    created       TEXT    NOT NULL
);
CREATE UNIQUE INDEX idx_projects_direct_bot ON projects(direct_bot_id)
    WHERE direct_bot_id IS NOT NULL;
CREATE INDEX idx_projects_side_bot ON projects(side_bot_id)
    WHERE side_bot_id IS NOT NULL;

CREATE TABLE project_bots (
    project_id TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    bot_id     TEXT    NOT NULL REFERENCES bots(id)     ON DELETE RESTRICT,
    position   INTEGER NOT NULL,
    PRIMARY KEY (project_id, bot_id)
);
CREATE INDEX idx_project_bots_bot ON project_bots(bot_id);

CREATE TABLE tasks (
    id               TEXT    PRIMARY KEY,
    number           INTEGER NOT NULL UNIQUE, -- workspace-monotonic (#1, #2, ...)
    project_id       TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title            TEXT    NOT NULL,
    description      TEXT    NOT NULL DEFAULT '',
    status           TEXT    NOT NULL DEFAULT 'todo'
                     CHECK (status IN ('todo','in_progress','waiting','delivered','canceled')),
    status_note      TEXT    NOT NULL DEFAULT '',
    waiting_wake_seq INTEGER NULL, -- bound Project wake seq while status = 'waiting'
    workspace        TEXT    NULL, -- optional custom directory path (e.g. Git worktree)
    created          TEXT    NOT NULL,
    updated          TEXT    NOT NULL
);
CREATE INDEX idx_tasks_project_status ON tasks(project_id, status);

CREATE TABLE task_assignees (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    bot_id  TEXT NOT NULL REFERENCES bots(id)  ON DELETE CASCADE,
    created TEXT NOT NULL,
    PRIMARY KEY (task_id, bot_id)
);
CREATE INDEX idx_task_assignees_bot ON task_assignees(bot_id);

CREATE TABLE task_tags (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    tag     TEXT NOT NULL, -- normalized lowercase ^[a-z0-9][a-z0-9:_-]{0,31}$
    PRIMARY KEY (task_id, tag)
);
CREATE INDEX idx_task_tags_tag ON task_tags(tag);

CREATE TABLE project_records (
    project_id TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    seq        INTEGER NOT NULL,
    author     TEXT    NOT NULL, -- 'owner', 'tearoom', or bot id
    at         TEXT    NOT NULL,
    content    TEXT    NOT NULL, -- compact JSON
    PRIMARY KEY (project_id, seq)
);

CREATE TABLE task_records (
    task_id TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    seq     INTEGER NOT NULL,
    author  TEXT    NOT NULL, -- 'owner', 'tearoom', bot id, or bound worker id
    at      TEXT    NOT NULL,
    content TEXT    NOT NULL, -- compact JSON
    PRIMARY KEY (task_id, seq)
);

CREATE TABLE idempotency (
    scope_type  TEXT    NOT NULL CHECK (scope_type IN ('project','task')),
    scope_id    TEXT    NOT NULL,
    author      TEXT    NOT NULL,
    key         TEXT    NOT NULL,
    fingerprint TEXT    NOT NULL,
    seq         INTEGER NOT NULL,
    PRIMARY KEY (scope_type, scope_id, author, key)
);

CREATE TABLE bot_inbox (
    project_id TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    bot_id     TEXT    NOT NULL REFERENCES bots(id)     ON DELETE CASCADE,
    inbox_seq  INTEGER NOT NULL, -- dense monotonic per (project_id, bot_id)
    source_key TEXT    NOT NULL, -- e.g. 'msg:<proj>:<seq>', 'worker:<wid>', 'worker_blocked:<wid>:<turn>:<state>', 'wake:<proj>:<seq>:<occ>'
    kind       TEXT    NOT NULL CHECK (kind IN ('message','worker_done','worker_blocked','wake')),
    ref_id     TEXT    NOT NULL, -- project seq, worker_id, or wake firing seq
    summary    TEXT    NOT NULL DEFAULT '',
    created    TEXT    NOT NULL,
    acked_at   TEXT    NULL,
    PRIMARY KEY (project_id, bot_id, inbox_seq),
    UNIQUE (project_id, bot_id, source_key)
);
CREATE INDEX idx_bot_inbox_unread ON bot_inbox(project_id, bot_id, inbox_seq)
    WHERE acked_at IS NULL;

CREATE TABLE bot_knocks (
    project_id     TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    bot_id         TEXT    NOT NULL REFERENCES bots(id)     ON DELETE CASCADE,
    panel          TEXT    NOT NULL,
    in_flight      INTEGER NOT NULL DEFAULT 0,
    last_knock_seq INTEGER NOT NULL DEFAULT 0, -- highest inbox_seq covered by last knock
    launch_fails   INTEGER NOT NULL DEFAULT 0,
    knock_retries  INTEGER NOT NULL DEFAULT 0,
    next_retry_ms  INTEGER NOT NULL DEFAULT 0,
    attention      TEXT    NOT NULL DEFAULT '', -- non-empty when budget exhausted -> Needs you
    PRIMARY KEY (project_id, bot_id)
);

CREATE TABLE active_bot_panels (
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    bot_id     TEXT NOT NULL,
    PRIMARY KEY (project_id, bot_id)
);

-- Legacy compatibility tables retained for pre-Model-B Format-6 databases;
-- under Model B all new Task notifications route into `bot_inbox`.
CREATE TABLE task_bot_inbox (
    task_id    TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    bot_id     TEXT    NOT NULL REFERENCES bots(id)  ON DELETE CASCADE,
    inbox_seq  INTEGER NOT NULL, -- dense monotonic per (task_id, bot_id)
    source_key TEXT    NOT NULL, -- e.g. 'task_note:<task>:<seq>', 'task_assignment:<task>:<seq>', 'worker:<wid>', 'wake:<proj>:<seq>:<occ>'
    kind       TEXT    NOT NULL CHECK (kind IN ('message','worker_done','wake')),
    ref_id     TEXT    NOT NULL, -- task:id:seq, worker_id, or wake firing seq
    summary    TEXT    NOT NULL DEFAULT '',
    created    TEXT    NOT NULL,
    acked_at   TEXT    NULL,
    PRIMARY KEY (task_id, bot_id, inbox_seq),
    UNIQUE (task_id, bot_id, source_key)
);
CREATE INDEX idx_task_bot_inbox_unread ON task_bot_inbox(task_id, bot_id, inbox_seq)
    WHERE acked_at IS NULL;

CREATE TABLE task_bot_knocks (
    task_id        TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    bot_id         TEXT    NOT NULL REFERENCES bots(id)  ON DELETE CASCADE,
    panel          TEXT    NOT NULL,
    in_flight      INTEGER NOT NULL DEFAULT 0,
    last_knock_seq INTEGER NOT NULL DEFAULT 0,
    launch_fails   INTEGER NOT NULL DEFAULT 0,
    knock_retries  INTEGER NOT NULL DEFAULT 0,
    next_retry_ms  INTEGER NOT NULL DEFAULT 0,
    attention      TEXT    NOT NULL DEFAULT '',
    PRIMARY KEY (task_id, bot_id)
);

CREATE TABLE active_task_bot_panels (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    bot_id  TEXT NOT NULL REFERENCES bots(id)  ON DELETE CASCADE,
    PRIMARY KEY (task_id, bot_id)
);

CREATE TABLE workers (
    id                TEXT    PRIMARY KEY, -- w-<8hex>
    task_id           TEXT    NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    caller_project_id TEXT    NULL REFERENCES projects(id) ON DELETE SET NULL,
    caller_task_id    TEXT    NULL REFERENCES tasks(id)    ON DELETE SET NULL,
    caller_bot_id     TEXT    NULL,
    command_json      TEXT    NOT NULL,
    cwd               TEXT    NOT NULL,
    panel             TEXT    NOT NULL,
    hc_address        TEXT    NULL, -- exact terminal instance address bound on launch/adopt
    baseline_turn     INTEGER NULL, -- hc turn counter observed prior to prompt submit
    state             TEXT    NOT NULL CHECK (state IN (
                          'pending','launching','running',
                          'done','empty','failed','canceled','lost','unconfirmed'
                      )),
    stop_requested    INTEGER NOT NULL DEFAULT 0, -- persisted stop intent before hc kill
    prompt_seq        INTEGER NOT NULL,
    result_seq        INTEGER NULL, -- explicit worker report Record seq only
    diagnostic_tail   TEXT    NULL, -- bounded raw terminal snapshot on empty/error (never formal result)
    exit_code         INTEGER NULL,
    signal            INTEGER NULL,
    error             TEXT    NOT NULL DEFAULT '',
    created           TEXT    NOT NULL,
    started_ms        INTEGER NULL,
    finished_ms       INTEGER NULL,
    cleaned_up        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_workers_task_state ON workers(task_id, state);
CREATE INDEX idx_workers_active ON workers(state, cleaned_up)
    WHERE state IN ('pending','launching','running') OR cleaned_up = 0;

CREATE TABLE wake_runs (
    project_id  TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    wake_seq    INTEGER NOT NULL,
    occurrence  INTEGER NOT NULL,
    name        TEXT    NOT NULL,
    started_ms  INTEGER NOT NULL,
    finished_ms INTEGER NULL,
    exit_code   INTEGER NULL,
    signal      INTEGER NULL,
    timed_out   INTEGER NOT NULL DEFAULT 0,
    settled     TEXT    NULL,
    refusal     TEXT    NULL,
    PRIMARY KEY (project_id, wake_seq, occurrence)
);
CREATE INDEX idx_wake_runs_unfinished ON wake_runs(project_id, wake_seq, occurrence)
    WHERE finished_ms IS NULL OR settled IS NULL;

CREATE TABLE wake_progress (
    project_id TEXT    NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    wake_seq   INTEGER NOT NULL,
    attempted  INTEGER NOT NULL,
    PRIMARY KEY (project_id, wake_seq)
);

CREATE TABLE staged_messages (
    id               TEXT    PRIMARY KEY,
    scope_type       TEXT    NOT NULL CHECK (scope_type IN ('project','task')),
    scope_id         TEXT    NOT NULL,
    author           TEXT    NOT NULL,
    target_bots_json TEXT    NOT NULL, -- JSON array of target bot IDs
    content_json     TEXT    NOT NULL, -- compact Record content JSON
    position         INTEGER NOT NULL,
    paused           INTEGER NOT NULL DEFAULT 0,
    created          TEXT    NOT NULL,
    updated          TEXT    NOT NULL
);
CREATE INDEX idx_staged_messages_scope ON staged_messages(scope_type, scope_id, position);
```

### Workspace settings keys (`workspace_settings`)

- `worker_policy`: JSON object storing `{defaultAgent, priority, allowCustomCommand, worktreePrompt, agents: {<id>: {allowed, model}}}`.
- `worker_cooldowns`: advisory JSON map of `<agent-id>` to `{until, reason, workerId, detectedAt}` recorded automatically when Worker diagnostics or `blocked` activity match provider usage/rate limits (default 15 minutes), surfaced by `tearoom worker policy show` (`cooldowns` / `recommendedAgent`).

## Record content wire shapes

Both `project_records.content` and `task_records.content` store compact JSON
with `&`, `<`, `>`, `\u2028`, and `\u2029` escaped.

| Stream | Kind | Exact JSON shape |
|---|---|---|
| `bot_inbox` `source_key` / `ref_id` | Task comment / handoff wakeup (Model B) | `source_key = 'task_note:<task>:<seq>'` (or `'task_assignment:<task>:<seq>'`), `kind = 'message'`, `ref_id = 'task:<task>:<seq>'` (on each notified Bot's Direct Project `bot_inbox`) |
| Project / Task | Plain note | `"<text>"` |
| Project | Addressed message | `{"text":"...","mentions":["<bot-id>\|owner"],"reply_to":42}` |
| Project / Task | Structured ask | `{"text":"<question>","mentions":["owner"],"ask":{"options":["<opt1>",{"label":"<opt2>","description":"...","recommended":true}],"questions":[{"question":"...","options":["..."]}]}}` (either `options`, `questions`, or `{}` for open-ended) |
| Project / Task | Ask skip (`owner`) | `{"text":"Skipped","reply_to":42,"quiet":true,"ask_action":"skip"}` |
| Task | Comment / reply | `{"text":"...","mentions":["<bot-id>"],"reply_to":5}` |
| Project | Standing wake | `{"text":"...","wake":{"to":["<bot-id>"],"task":"<task-id>",...}}` |
| Project | Wake firing (`tearoom`) | `{"type":"wake_event","source_seq":12,"mentions":["<bot-id>"],"text":"...","wake_event":{"ending":"fired",...}}` |
| Task | Status transition | `{"type":"task_status","from":"todo","to":"in_progress","text":"..."}` |
| Task | Worker spawn | `{"type":"worker_spawn","worker_id":"w-...","command":["..."],"cwd":"...","prompt":"..."}` |
| Task | Worker report (`w-...`) | `{"type":"worker_report","worker_id":"w-...","text":"..."}` |
| Task | Worker blocked (`tearoom`) | `{"type":"worker_blocked","worker_id":"w-...","state":"blocked\|error","turn":1,"activity":"...","diagnostic_tail":"...","woke":["<bot-id>"]}` |
| Task | Worker input (`owner` / `<bot-id>`) | `{"type":"worker_input","worker_id":"w-...","action":"text\|keys\|interrupt","detail":"...","before_state":"blocked","reason":"..."}` |
| Task | Worker settled (`tearoom`) | `{"type":"worker_done","worker_id":"w-...","ending":"done\|empty\|failed\|canceled\|lost\|unconfirmed","result_seq":7,"exit_code":0,"duration_ms":42000,"text":"..."}` |

## File contracts

- **`bots/<bot_id>/{SOUL.md,MEMORY.md,memory/,AGENTS.md,CLAUDE.md}`** stay
  plain Markdown files for Bot sessions. Workers have no Bot home.
- **`projects/<project_id>/`** is the shared Project folder. The owner and
  Agents choose names and structure for notes, decisions, and other resources.
  Tearoom creates only `files/` inside it. Attachment uploads and previews stay
  scoped to that child. Renaming a Project preserves the whole folder. Deleting
  the Project removes it, including user-created content.
  Bot sessions receive their session Project's `TEAROOM_PROJECT_DIR` and
  `TEAROOM_PROJECT_FILES` (the child). Workers receive both paths for the
  Task's Project. For a Task from another Project, use
  [task show](cli.md#tasks) to resolve its own Project folder.
- **`tasks/<task_id>/files/`** holds task-scoped deliverables, logs,
  screenshots, and `.html` walkthroughs (`TEAROOM_TASK_FILES`). The
  [Worker working directory](../domain/concepts.md#worker) is independent.
- **`theme.toml`** is an optional workspace configuration file holding
  `appearance` (`system` | `light` | `dark`), `theme` (`celadon` — retained as
  the default compatibility config key name while the visual palette is
  untinted monochrome neutral with a restrained tea-green micro-accent; legacy
  preset names normalize to `celadon`), and optional `[dark]` / `[light]` CSS
  token overrides.
