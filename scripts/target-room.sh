#!/usr/bin/env bash
# Evaluation: E1 — Format-6 Store through the public CLI.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="$PWD/bin/tearoom"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export TEAROOM_HOME="$WORK/ws"
export TEAROOM_SERVICE_DIR="$WORK/service"
export TEAROOM_HC_AUTOSTART=0
export HC_SOCKET="$WORK/absent-hc.sock"
export HOME="$WORK/home"
mkdir -p "$HOME"

reject() {
  if "$@" >/dev/null 2>&1; then
    printf 'Unexpected success: %s\n' "$*" >&2
    exit 1
  fi
}

"$BIN" bot create --name lead --command /bin/false >/dev/null
"$BIN" bot create --name reviewer --command /bin/false >/dev/null
test -z "$("$BIN" project list)"
"$BIN" project create --title main --bot lead,reviewer >/dev/null
reject "$BIN" project create --title unstaffed --bot missing
"$BIN" task create --project main --title build --tag Backend --tag Core >/dev/null
"$BIN" task create --project main --title review >/dev/null
"$BIN" task list --project main --status todo --tag backend >"$WORK/tasks.jsonl"
"$BIN" task status --task build --set in_progress --text Started >/dev/null
"$BIN" task status --task build --set delivered --text Accepted --idempotency-key delivered >/dev/null
"$BIN" task status --task build --set delivered --text Accepted --idempotency-key delivered >/dev/null
reject "$BIN" worker spawn --task build --command /bin/false --prompt Late

# Only service activation can fail here. Durable writes are checked below.
"$BIN" worker spawn --task review --command /bin/false --prompt Review --idempotency-key dispatch >/dev/null 2>&1 || true
"$BIN" worker spawn --task review --command /bin/false --prompt Review --idempotency-key dispatch >/dev/null 2>&1 || true
"$BIN" project send --project main --text 'Please review' --to @reviewer --idempotency-key ask >/dev/null 2>&1 || true
"$BIN" project send --project main --text 'Please review' --to @reviewer --idempotency-key ask >/dev/null 2>&1 || true
"$BIN" project inbox --project main --bot reviewer >"$WORK/inbox.jsonl"
cmp "$WORK/inbox.jsonl" <("$BIN" project inbox --project main --bot reviewer)
"$BIN" project inbox ack --project main --bot reviewer --up-to 1 >/dev/null
test -z "$("$BIN" project inbox --project main --bot reviewer)"

for n in {1..12}; do
  "$BIN" task note --task review --text "independent append $n" >/dev/null &
done
wait
"$BIN" task read --task review >"$WORK/review.jsonl"

python3 - "$WORK" <<'PY'
import json
from pathlib import Path
import sqlite3
import sys

work = Path(sys.argv[1])
workspace = work / "ws"
db = sqlite3.connect(workspace / "tearoom.sqlite")
assert db.execute("PRAGMA user_version").fetchone() == (6,)
tables = {row[0] for row in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
assert tables == {
    "active_bot_panels", "active_task_bot_panels", "bot_inbox", "bot_knocks", "bots",
    "counters", "idempotency", "project_bots", "project_records", "projects",
    "staged_messages", "task_assignees", "task_bot_inbox", "task_bot_knocks",
    "task_records", "task_tags", "tasks", "wake_progress", "wake_runs", "workers",
    "workspace_settings",
}, tables
tasks = [json.loads(line) for line in (work / "tasks.jsonl").read_text().splitlines()]
assert [task["title"] for task in tasks] == ["build"], tasks
for directory in ("projects", "tasks"):
    assert list((workspace / directory).glob("*/files")), directory
inbox = [json.loads(line) for line in (work / "inbox.jsonl").read_text().splitlines()]
assert len(inbox) == 1 and inbox[0]["inbox_seq"] == 1, inbox
assert db.execute("SELECT count(*) FROM workers").fetchone() == (1,)
assert db.execute("SELECT count(*) FROM project_records").fetchone() == (1,)
assert db.execute("SELECT count(*) FROM task_records WHERE json_extract(content, '$.to')='delivered'").fetchone() == (1,)
review = [json.loads(line) for line in (work / "review.jsonl").read_text().splitlines()]
assert [record["seq"] for record in review] == list(range(1, 16)), review
assert json.loads(review[0]["content"] if isinstance(review[0]["content"], str) else json.dumps(review[0]["content"]))["type"] == "task_created"
print("E1 passed: Format-6 schema, workspaces, directories, atomic status and inbox, idempotency, and concurrent appends")
PY
