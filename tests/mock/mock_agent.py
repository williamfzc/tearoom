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
    with (files / "started").open("a") as starts:
        starts.write(f"{os.environ['TEAROOM_WORKER']}\n")
    if mode == "recovery-first":
        while not (files / "release-first").exists():
            time.sleep(0.05)
        cli("worker", "report", "--text", "first shard verified")
        return
    if mode == "recovery-last":
        while not (files / "release-last").exists():
            time.sleep(0.05)
        cli("worker", "report", "--text", "final shard verified")
        return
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


def task_recovery(project):
    """Create and recover one waiting Task without a Plan Record.

    The first Worker is released by the journey after the initial Bot has
    acknowledged its owner message. The second stays parked until the fresh
    Bot has observed the newer owner constraint. This makes the process
    boundary and the early/final batch decisions observable from project
    files, while all durable work uses the normal Task and Worker CLI.
    """
    files = Path(os.environ["TEAROOM_PROJECT_FILES"])
    actor = os.environ["TEAROOM_ACTOR"]
    records = cli("project", "read", "--project", project)
    tasks = cli("task", "list", "--project", project)
    if not tasks:
        task = cli(
            "task", "create", "--project", project, "--title", "Recover the batch",
            "--description",
            "Goal: recover the shard batch after a Bot restart. Completion criteria: wait for both Worker results, apply owner constraints, and deliver once with the checksum.",
        )[0]
        task_id = task["id"]
        first = cli("worker", "spawn", "--task", task_id, "--command", "/usr/bin/python3",
                    "--arg", __file__, "--arg", "worker-recovery-first", "--arg", binary,
                    "--prompt", "Collect the first shard", "--idempotency-key", "recovery:first")[0]
        last = cli("worker", "spawn", "--task", task_id, "--command", "/usr/bin/python3",
                   "--arg", __file__, "--arg", "worker-recovery-last", "--arg", binary,
                   "--prompt", "Collect the final shard", "--idempotency-key", "recovery:last")[0]
        worker_ids = [first["id"], last["id"]]
        cli("task", "status", "--task", task_id, "--set", "waiting",
            "--text", "Waiting for Workers " + ", ".join(worker_ids),
            "--idempotency-key", "recovery:waiting")
        (files / "batch-ready").write_text(json.dumps({
            "pid": os.getpid(), "actor": actor, "task": task_id, "workers": worker_ids,
        }))
        return

    task = tasks[0]
    task_id = task["id"]
    workers = cli("worker", "list", "--task", task_id)
    task_records = cli("task", "read", "--task", task_id)
    constraint = next(
        (text(r) for r in records if text(r).startswith("Revised constraint:")), None
    )
    has_constraint = constraint is not None
    done = [worker for worker in workers if worker["state"] == "done"]
    if done and len(done) < len(workers):
        has_first_progress = any(
            text(record) == "First Worker result recorded; waiting for the remaining Worker"
            for record in task_records
        )
        if not has_first_progress:
            cli("task", "note", "--task", task_id, "--quiet",
                "--text", "First Worker result recorded; waiting for the remaining Worker",
                "--idempotency-key", "recovery:first-progress")
        if not (files / "early-result").exists():
            (files / "early-result").write_text(str(os.getpid()))
        if has_constraint:
            (files / "constraint-seen").write_text(str(os.getpid()))
        return
    if not has_constraint or len(done) != len(workers) or not workers:
        return
    if task["status"] == "delivered":
        return
    cli("task", "note", "--task", task_id, "--quiet",
        "--text", f"Integrated both Worker results; {constraint}",
        "--idempotency-key", "recovery:integrated")
    cli("task", "status", "--task", task_id, "--set", "delivered",
        "--text", "Both Workers completed; delivered once",
        "--idempotency-key", "recovery:delivered")
    cli("project", "send", "--project", project, "--quiet",
        "--text", "Batch complete: checksum included",
        "--idempotency-key", "recovery:complete")
    (files / "integrated").write_text(str(os.getpid()))


def text(record):
    content = record["content"]
    return content if isinstance(content, str) else content.get("text", "")


def mark_session(project, task=""):
    """Record which Bot and Project/Task this process was launched for."""
    actor = os.environ["TEAROOM_ACTOR"]
    if task:
        files = Path(os.environ["TEAROOM_TASK_FILES"])
        (files / f"ran-{actor}").write_text(json.dumps({
            "pid": os.getpid(),
            "actor": actor,
            "task": task,
            "project": project,
            "task_files": os.environ["TEAROOM_TASK_FILES"],
            "cwd": os.getcwd(),
        }))
    else:
        files = Path(os.environ["TEAROOM_PROJECT_FILES"])
        (files / f"ran-{actor}").write_text(json.dumps({
            "pid": os.getpid(),
            "actor": actor,
            "project": project,
            "files": os.environ["TEAROOM_PROJECT_FILES"],
            "cwd": os.getcwd(),
        }))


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
    task = os.environ.get("TEAROOM_TASK", "")
    files = Path(os.environ["TEAROOM_TASK_FILES"] if task else os.environ["TEAROOM_PROJECT_FILES"])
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
        rows = (cli("task", "inbox", "--task", task) if task
                else cli("project", "inbox", "--project", project))
        if rows:
            if mode == "crash-read" and not (files / "read-before-crash").exists():
                (files / "read-before-crash").write_text(str(rows[-1]["inbox_seq"]))
                os.kill(os.getpid(), signal.SIGKILL)
            if mode == "task-recovery":
                task_recovery(project)
            if mode == "mark":
                mark_session(project, task)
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
            if task:
                cli("task", "inbox", "ack", "--task", task, "--up-to",
                    str(rows[-1]["inbox_seq"]))
            else:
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
