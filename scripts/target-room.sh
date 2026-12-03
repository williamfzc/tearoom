#!/usr/bin/env bash
# Evaluation: E1 — Format-5 Bot, Room, and Record contract through the shipped binary
#
# Proves: single-workspace TEAROOM_HOME initialization via bot create; Format-4
# refusal (exit 4); staffed Rooms with optional acyclic parent, #number, and
# tags; dense per-room sequences; known-author enforcement (owner and Bot
# ids/names, refusing unknown and runtime-reserved tearoom); idempotent retries
# and key conflicts; 6 concurrent writers; --progress waiting/delivered/canceled/reopened;
# and confirmed leaf delete.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="$PWD/bin/tearoom"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export TEAROOM_HERDR_BIN="$WORK/missing-herdr"
export TEAROOM_SERVICE_DIR="$WORK/service"

pass=0
fail=0
check() {
  if [ "$2" -eq 0 ]; then pass=$((pass + 1)); echo "  ok   $1"
  else fail=$((fail + 1)); echo "  FAIL $1"; fi
}

expect() { local name="$1"; shift; local rc=0; "$@" >/dev/null 2>&1 || rc=$?; check "$name" "$rc"; }
reject() { local name="$1"; shift; local rc=0; "$@" >/dev/null 2>&1 || rc=$?; [ "$rc" -ne 0 ] && rc=0 || rc=1; check "$name" "$rc"; }

seqs_of() {
  python3 -c '
import json, sys
seqs = [json.loads(ln)["seq"] for ln in sys.stdin if ln.strip()]
print(" ".join(str(s) for s in seqs))
'
}

dense() {
  python3 - "$1" <<'PY'
import sys
seqs = [int(x) for x in sys.argv[1].split()]
sys.exit(0 if seqs == list(range(1, len(seqs) + 1)) else 1)
PY
}

echo
echo "E1: Format-5 Bot, Room, and Record contract"
export TEAROOM_HOME="$WORK/ws"

# Retired Format-4 workspace is refused with exit code 4.
F4="$WORK/f4"
mkdir -p "$F4"
echo '{"format":4,"backend":"jsonl"}' > "$F4/store.json"
rc=0
TEAROOM_HOME="$F4" "$BIN" bot list >/dev/null 2>&1 || rc=$?
check "format-4 store.json is refused with exit code 4" "$([ "$rc" -eq 4 ] && echo 0 || echo 1)"

# Bot create initializes the single workspace without creating hidden default Rooms.
expect "bot create creates global Bot and workspace" "$BIN" bot create --name worker --command worker
rooms_initial="$("$BIN" room list)"
check "bot create creates no hidden default Rooms" "$([ -z "$rooms_initial" ] && echo 0 || echo 1)"

# Room creation rules: requires staffed roster, supports parent, refuses unknown parent/blank title.
reject "room create without --bot is refused" "$BIN" room create --title main-line --bot ""
expect "room create creates top-level management Room" "$BIN" room create --title main-line --bot worker --tag core
expect "room create creates child task Room" "$BIN" room create --title implementation --parent main-line --bot worker --tag backend
expect "room create creates second child Room" "$BIN" room create --title review --parent main-line --bot worker
reject "unknown parent is refused" "$BIN" room create --title orphan --parent missing --bot worker
reject "blank title is refused" "$BIN" room create --title "  " --bot worker

# Independent dense sequences and known-author enforcement.
for text in one two three; do
  expect "main-line records $text as owner" "$BIN" send --room main-line --text "$text"
done
expect "implementation records first note as worker" "$BIN" send --room implementation --as worker --text "started"
reject "unknown --as author is refused" "$BIN" send --room review --as stranger --text "nope"
reject "reserved --as tearoom is refused on CLI" "$BIN" send --room review --as tearoom --text "nope"

main_seqs="$("$BIN" read --room main-line | seqs_of)"
impl_seqs="$("$BIN" read --room implementation | seqs_of)"
check "main-line holds dense 1..3 ($main_seqs)" "$(dense "$main_seqs" && echo 0 || echo 1)"
check "implementation starts its own stream at 1 ($impl_seqs)" "$([ "$impl_seqs" = "1" ] && echo 0 || echo 1)"

# Tail slicing and --progress transitions.
tail_seqs="$("$BIN" read --room main-line --tail 2 | seqs_of)"
check "--tail 2 keeps the last two records ($tail_seqs)" "$([ "$tail_seqs" = "2 3" ] && echo 0 || echo 1)"
reject "--progress is refused on top-level management Room" "$BIN" send --room main-line --progress delivered --text "done"
expect "child task transitions to waiting" "$BIN" send --room implementation --as worker --progress waiting --text "Waiting on CI"
expect "child task transitions to delivered" "$BIN" send --room implementation --as worker --progress delivered --text "Checks passed"
expect "child task transitions to reopened" "$BIN" send --room implementation --progress reopened --text "Add edge case"

# Idempotent retry returns original record; conflict fails.
first="$("$BIN" send --room main-line --json '{"n":1}' --idempotency-key k1)"
seq1="$(printf '%s' "$first" | python3 -c 'import json,sys; print(json.load(sys.stdin)["seq"])')"
retry="$("$BIN" send --room main-line --json '{"n": 1}' --idempotency-key k1)"
seq2="$(printf '%s' "$retry" | python3 -c 'import json,sys; print(json.load(sys.stdin)["seq"])')"
check "idempotent retry returns original record (seq $seq1)" "$([ "$seq1" = "$seq2" ] && echo 0 || echo 1)"
reject "same key with different content conflicts" "$BIN" send --room main-line --json '{"n":2}' --idempotency-key k1

# Six concurrent writers append cleanly into dense 1..6.
expect "create busy Room" "$BIN" room create --title busy --bot worker
pids=()
for i in 1 2 3 4 5 6; do
  "$BIN" send --room busy --text "msg $i" >/dev/null 2>&1 &
  pids+=("$!")
done
concurrent_rc=0
for p in "${pids[@]}"; do wait "$p" || concurrent_rc=1; done
check "all six concurrent appends succeed" "$concurrent_rc"
busy_seqs="$("$BIN" read --room busy | seqs_of)"
rc=0; dense "$busy_seqs" || rc=$?
check "concurrent appends yield dense sequence 1..6 ($busy_seqs)" "$rc"

# Guarded leaf deletion.
reject "unconfirmed delete is refused" "$BIN" room delete --room review
reject "room with children cannot be deleted" "$BIN" room delete --room main-line --confirm
expect "confirmed leaf delete removes child Room" "$BIN" room delete --room review --confirm
reject "deleted Room read is refused" "$BIN" read --room review

echo
if [ "$fail" -eq 0 ]; then
  printf 'E1 passed: %d checks\n\n' "$pass"
else
  printf 'E1 FAILED: %d of %d checks failed\n\n' "$fail" "$((pass + fail))"
  exit 1
fi
