"""Scripted OSC 7501 peers for the Format-6 process journeys."""

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time


def status(state):
    print(f"\x1b]7501;state={state}\x07", end="", flush=True)


def cli(*args):
    result = subprocess.run([os.environ["TEAROOM_CLI"], *args], capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(f"{args}: {result.stderr}")
    return [json.loads(line) for line in result.stdout.splitlines() if line]


def worker(mode):
    files = Path(os.environ["TEAROOM_TASK_FILES"])
    (files / "started").write_text("yes")
    if mode == "block":
        status("blocked")
        time.sleep(0.65)
        status("idle")
        while not (files / "unblock").exists():
            time.sleep(0.05)
        status("working")
    if mode == "fail":
        print("diagnostic from failed worker", flush=True)
        sys.exit(17)
    if mode == "read":
        task = os.environ["TEAROOM_TASK"]
        context = next(r for r in cli("task", "read", "--task", task)
                       if r["author"] == "owner" and text(r))
        cli("worker", "report", "--text", text(context))
        return
    if mode != "empty":
        cli("worker", "report", "--text", "verified artifact")
    else:
        print("diagnostic from unreported worker", flush=True)
    if mode == "exit":
        return
    status("done")
    while True:
        time.sleep(1)


def plan_takeover(project):
    files = Path(os.environ["TEAROOM_PROJECT_FILES"])
    records = cli("project", "read", "--project", project)
    plans = [r for r in records if text(r).startswith("## Plan\n") and
             r["author"] in (os.environ["TEAROOM_ACTOR"], "owner")]
    if not plans:
        titles = ["First shard", "Second shard"]
        tasks = [cli("task", "create", "--project", project, "--title", title)[0]["id"]
                 for title in titles]
        for i, task in enumerate(tasks):
            cli("worker", "spawn", "--task", task, "--command", "/usr/bin/python3",
                "--arg", __file__, "--arg", "worker-exit", "--arg", binary,
                "--prompt", titles[i], "--idempotency-key", f"batch:{i}")
        cli("project", "send", "--project", project, "--quiet", "--text",
            "## Plan\n" + json.dumps(tasks))
        (files / "planned").write_text(str(os.getpid()))
        return
    plan = plans[-1]
    tasks = json.loads(text(plan).split("\n", 1)[1])
    if not all(any(w["state"] == "done" for w in cli("worker", "list", "--task", task))
               for task in tasks):
        return
    if not any(text(r) == "Revised constraint" for r in records if r["seq"] > plan["seq"]):
        return
    for task in tasks:
        cli("task", "status", "--task", task, "--set", "delivered", "--text", "Review passed",
            "--idempotency-key", f"deliver:{task}")
    cli("project", "send", "--project", project, "--quiet", "--text", "Batch complete",
        "--idempotency-key", "batch-complete")
    (files / "taken-over").write_text(str(os.getpid()))


def text(record):
    content = record["content"]
    return content if isinstance(content, str) else content.get("text", "")


def mark_session(project):
    """Record which Bot and Project this process was launched for."""
    actor = os.environ["TEAROOM_ACTOR"]
    files = Path(os.environ["TEAROOM_PROJECT_FILES"])
    (files / f"ran-{actor}").write_text(json.dumps({
        "pid": os.getpid(),
        "actor": actor,
        "project": project,
        "files": os.environ["TEAROOM_PROJECT_FILES"],
    }))


def own_plan(project):
    """Start a Plan of one's own; never adopt a peer Bot's Plan. Like
    plan_takeover, a Plan counts as one's own only when its author is
    TEAROOM_ACTOR or the owner."""
    actor = os.environ["TEAROOM_ACTOR"]
    files = Path(os.environ["TEAROOM_PROJECT_FILES"])
    records = cli("project", "read", "--project", project)
    mine = [r for r in records if text(r).startswith("## Plan\n") and
            r["author"] in (actor, "owner")]
    if mine:
        return
    cli("project", "send", "--project", project, "--quiet", "--text",
        "## Plan\nOwned by " + actor)
    (files / f"planned-{actor}").write_text(str(os.getpid()))


def relay(project, rows, mode):
    """Relay one addressed item to the peer, with a fixed two-hop boundary."""
    if mode == "relay-a":
        expected = "Owner to A"
        reply = "A to B"
    else:
        expected = "A to B"
        reply = "B to A"
    records = cli("project", "read", "--project", project)
    handled = [
        next(record for record in records if str(record["seq"]) == row["ref_id"])
        for row in rows if row["kind"] == "message"
    ]
    if not any(text(record) == expected for record in handled):
        return
    project_row = cli("project", "show", "--project", project)[0]
    peer = next(bot for bot in project_row["bots"]
                if bot != os.environ["TEAROOM_ACTOR"])
    cli("project", "send", "--project", project, "--to", f"@{peer}",
        "--text", reply)


def bot(mode):
    project = os.environ["TEAROOM_PROJECT"]
    files = Path(os.environ["TEAROOM_PROJECT_FILES"])
    if mode == "hold-ready":
        while not (files / "ready").exists():
            time.sleep(0.05)
    status("idle")
    for line in sys.stdin:
        if "[TEAROOM HOOK]" not in line:
            continue
        if mode == "deaf":
            with (files / "knocks").open("a") as log:
                log.write(str(os.getpid()) + "\n")
            continue
        status("working")
        if mode == "hold":
            (files / "held-pid").write_text(str(os.getpid()))
            while not (files / "release").exists():
                time.sleep(0.05)
        rows = cli("project", "inbox", "--project", project)
        if rows:
            if mode == "crash-read" and not (files / "read-before-crash").exists():
                (files / "read-before-crash").write_text(str(rows[-1]["inbox_seq"]))
                os.kill(os.getpid(), signal.SIGKILL)
            if mode == "plan":
                plan_takeover(project)
            if mode == "mark":
                mark_session(project)
            if mode == "own-plan":
                own_plan(project)
            if mode == "ask" and any(row["summary"] == "Ask for a decision" for row in rows):
                cli("project", "send", "--project", project, "--json", json.dumps({
                    "text": "Proceed?", "mentions": ["owner"], "ask": {"options": ["Yes", "No"]},
                }))
            if mode in ("relay-a", "relay-b"):
                relay(project, rows, mode)
            batch_name = (f"relay-batches-{os.environ['TEAROOM_ACTOR']}"
                          if mode in ("relay-a", "relay-b") else "batches")
            with (files / batch_name).open("a") as batch:
                batch.write(json.dumps([r["inbox_seq"] for r in rows]) + "\n")
            cli("project", "inbox", "ack", "--project", project, "--up-to",
                str(rows[-1]["inbox_seq"]))
        status("done" if mode == "done" else "idle")


mode, binary = sys.argv[1:3]
if mode == "dying":
    with (Path(os.environ["TEAROOM_PROJECT_FILES"]) / "launches").open("a") as log:
        log.write(str(os.getpid()) + "\n")
    sys.exit(9)
if mode.startswith("worker-"):
    status("idle")
    next(sys.stdin)
    status("working")
    worker(mode.removeprefix("worker-"))
else:
    bot(mode)
