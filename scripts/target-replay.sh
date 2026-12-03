#!/usr/bin/env bash
# Evaluation: E2 — replay across real processes, no stored read progress
#
# Proves: different real processes act on the same TEAROOM_HOME workspace; a
# later process replays from an explicit eN boundary after the writer exited; no
# session or cursor files exist in $HOME; every invocation picks its own
# boundary; workspace history stays consistent across processes.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="$PWD/bin/tearoom"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export TEAROOM_HERDR_BIN="$WORK/missing-herdr"
export TEAROOM_SERVICE_DIR="$WORK/service"
export TEAROOM_HOME="$WORK/ws"
export HOME="$WORK/home"
export PYTHONDONTWRITEBYTECODE=1
mkdir -p "$HOME"

pass=0
fail=0
check() {
  if [ "$2" -eq 0 ]; then pass=$((pass + 1)); echo "  ok   $1"
  else fail=$((fail + 1)); echo "  FAIL $1"; fi
}
expect() { local name="$1"; shift; local rc=0; "$@" >/dev/null 2>&1 || rc=$?; check "$name" "$rc"; }

seqs_of() {
  python3 -c '
import json, sys
seqs = [json.loads(ln)["seq"] for ln in sys.stdin if ln.strip()]
print(" ".join(str(s) for s in seqs))
'
}

echo
echo "E2: one Format-5 workspace across real processes"

expect "process 1: bot create creates the workspace" "$BIN" bot create --name alice --command alice
expect "process 1: room create creates main-line" "$BIN" room create --title main-line --bot alice
expect "process 1: records event one" "$BIN" send --room main-line --as alice --text "first"
expect "process 1: records event two" "$BIN" send --room main-line --as alice --json '{"plan":2}'
expect "process 1: records event three" "$BIN" send --room main-line --as alice --text "third"

replay="$("$BIN" read --room main-line --after e1)"
rc=0
printf '%s\n' "$replay" | python3 -c '
import json, sys
records = [json.loads(ln) for ln in sys.stdin if ln.strip()]
seqs = [r["seq"] for r in records]
sys.exit(0 if seqs == [2, 3] and all(r["author"].startswith("alice-") for r in records) else 1)
' || rc=$?
check "process 2 replays records 2 and 3 from e1 boundary" "$rc"

expect "process 3: alice appends record four" "$BIN" send --room main-line --as alice --text "fourth"
full="$("$BIN" read --room main-line)"
rc=0
printf '%s\n' "$full" | python3 -c '
import json, sys
records = [json.loads(ln) for ln in sys.stdin if ln.strip()]
seqs = [r["seq"] for r in records]
sys.exit(0 if seqs == [1, 2, 3, 4] else 1)
' || rc=$?
check "process 3 reads complete dense history 1..4" "$rc"

echo
echo "E2: no session or cursor files in HOME"
leftovers="$(find "$HOME" -type f | head -5)"
check "client HOME directory holds no session/cursor files" "$([ -z "$leftovers" ] && echo 0 || echo 1)"

one="$("$BIN" read --room main-line --after e1 | seqs_of)"
two="$("$BIN" read --room main-line --after e1 | seqs_of)"
check "independent invocations replay the same boundary (e1 -> 2 3 4)" \
  "$([ "$one" = "$two" ] && [ "$one" = "2 3 4" ] && echo 0 || echo 1)"

expect "process 4: alice appends fifth record" "$BIN" send --room main-line --as alice --text "fifth"
final="$("$BIN" read --room main-line | seqs_of)"
check "history stays consistent across processes: 1..5" \
  "$(printf '%s' "$final" | grep -q '^1 2 3 4 5$' && echo 0 || echo 1)"

echo
if [ "$fail" -eq 0 ]; then
  printf 'E2 passed: %d checks\n\n' "$pass"
else
  printf 'E2 FAILED: %d of %d checks failed\n\n' "$fail" "$((pass + fail))"
  exit 1
fi
