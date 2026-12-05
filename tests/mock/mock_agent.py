#!/usr/bin/env python3
"""A stand-in for an Agent CLI, for the story journeys under tests/service/.

Tearoom starts it exactly as it starts a real Agent: as a Bot's `command`, in
`bots/<id>/`, with `TEAROOM_ACTOR`. It shares what a real Agent has. It reports
its state over OSC 7501. Each wake reaches it as the envelope typed into its
terminal. It acts only through the `tearoom` binary the envelope names. It
keeps no memory: every start is a new process that decides from what it reads.

Usage: mock_agent.py ROLE STYLE

  ROLE   worker | coordinator
  STYLE  guide     does what the Bot guide (src/skill.txt) asks of that role
         literal   does only what it is told, in the words it is told: a
                   worker takes an assignment off the envelope's own text and
                   reads the Room only where the envelope orders it, as a
                   firing's envelope does; a coordinator starts a task with a
                   note unless its guide says a note wakes nobody. Each is the
                   reading a real Agent fell into on 2026-12-05
                   (docs/evaluations.md), so the literal style fails again if
                   the envelope or the guide stops saying what it says now.

Jobs travel as plain text a test can read and assert:

  a worker's assignment  file=<name> | text=<content> | wait=<marker path> | exit=<code>
  a coordinator's brief  one `job @<bot>: <a worker's assignment>` line per job

`wait` parks the job on a wake whose command ends once the marker file exists,
so the test, not a timer, decides when each result returns.
"""
import json
import os
import re
import select
import shlex
import subprocess
import sys
import tty

IDLE = b"\x1b]7501;state=idle\x07"
WORKING = b"\x1b]7501;state=working\x07"
UNTRUSTED = "[UNTRUSTED PEER/USER MESSAGE CONTENT"
# The Record's text follows the envelope's last header line; this is the quiet
# time after which the rest of the paste counts as arrived.
DRAIN_SECS = 0.5
PLAN = "## Plan\n"


def report(state):
    os.write(1, state)


def say(message):
    os.write(1, ("[mock] " + message + "\n").encode())


class Lines:
    """The terminal's input as lines, with nothing echoed back. Lines already
    read out of a chunk stay here until taken, so a caller that stops at one
    line loses none of those after it."""

    def __init__(self):
        self.pending = b""
        self.ready = []

    def read(self, quiet):
        """Yields the lines already here, then those that arrive; returns
        once `quiet` seconds pass with nothing left to yield."""
        while True:
            while self.ready:
                yield self.ready.pop(0)
            if not select.select([0], [], [], quiet)[0]:
                return
            chunk = os.read(0, 65536)
            if not chunk:
                sys.exit(0)
            self.pending += chunk
            parts = re.split(rb"\r\n|\r|\n", self.pending)
            self.pending = parts.pop()
            self.ready.extend(part.decode("utf-8", "replace") for part in parts)


class Envelope:
    """What one wake typed into the terminal, filled in line by line."""

    def __init__(self):
        self.room = self.seq = self.author = None
        self.woken_by = None
        self.files = None
        self.read_cmd = self.reply_cmd = None
        self.first_action = None
        self.text = ""
        self.complete = False

    def feed(self, line):
        for head, field in (
            ("Record: ", "record"),
            ("Author: ", "author"),
            ("Woken by wake ", "woken_by"),
            ("Files dir (TEAROOM_ROOM_FILES): ", "files"),
            ("Read history: ", "read_cmd"),
            ("Reply in Room: ", "reply_cmd"),
        ):
            if line.startswith(head):
                value = line[len(head):]
                if field == "record":
                    self.room, _, self.seq = value.partition("#")
                else:
                    setattr(self, field, value)
                return
        if line.startswith("First action, before anything else: `"):
            # The one command the envelope orders, between backticks.
            self.first_action = line.split("`", 2)[1]
            return
        self.complete = line.startswith(UNTRUSTED)

    @property
    def exe(self):
        """The `tearoom` binary the envelope's own commands name."""
        match = re.search(r"'([^']+)' read --room", self.read_cmd or "")
        return match.group(1) if match else os.environ.get("TEAROOM_BIN", "tearoom")


class Reader:
    """Reads one envelope after another from the terminal's input. An envelope
    cut short by a pause in the paste is finished by what arrives later."""

    def __init__(self):
        self.lines = Lines()
        self.envelope = Envelope()

    def next(self):
        """The next complete envelope, or None if nothing completed in time."""
        for line in self.lines.read(DRAIN_SECS):
            self.envelope.feed(line)
            if self.envelope.complete:
                envelope, self.envelope = self.envelope, Envelope()
                # The Record's own text follows; keep what arrives in time.
                envelope.text = "\n".join(self.lines.read(DRAIN_SECS))
                return envelope
        return None


def tearoom(envelope, *args):
    result = subprocess.run([envelope.exe, *args], capture_output=True, text=True)
    if result.returncode != 0:
        raise RuntimeError("tearoom %s: %s" % (" ".join(args[:3]), result.stderr.strip()))
    return result.stdout


def ordered(command):
    """A command line the envelope quotes, run exactly as written; its output."""
    result = subprocess.run(command, shell=True, capture_output=True, text=True)
    if result.returncode != 0:
        raise RuntimeError("an envelope command failed: %s" % result.stderr.strip())
    return result.stdout


def records(envelope, room):
    return [json.loads(line) for line in tearoom(envelope, "read", "--room", room).splitlines() if line.strip()]


def send(envelope, room, *args):
    tearoom(envelope, "send", "--room", room, *args)


def text_of(record):
    content = record["content"]
    return content.get("text", "") if isinstance(content, dict) else str(content)


def parse_spec(line):
    spec = {}
    for part in line.split("|"):
        key, sep, value = part.strip().partition("=")
        if sep:
            spec[key.strip()] = value.strip()
    return spec


# --- worker -----------------------------------------------------------------

def assignment(rows, actor):
    """The latest message another author addressed to this Bot; a runtime
    event such as a firing carries a `type` and is not one."""
    for record in reversed(rows):
        content = record["content"]
        if (record["author"] != actor and isinstance(content, dict)
                and actor in (content.get("mentions") or []) and "type" not in content):
            return text_of(record)
    return ""


def park(envelope, spec):
    # To wait, leave a wake and end the turn; the text carries the next step.
    command = "while [ ! -f %s ]; do sleep 0.2; done; exit %s" % (
        shlex.quote(spec["wait"]), spec.get("exit", "0"))
    send(envelope, envelope.room, "--json", json.dumps({
        "text": "Waiting for %s; when it ends I will write %s and record delivered."
                % (os.path.basename(spec["wait"]), spec["file"]),
        "wake": {"to": ["@self"], "run": {"command": ["sh", "-c", command]}},
    }))


def finish(envelope, rows):
    """The job the Room holds for this Bot, unless it was done already."""
    actor = os.environ["TEAROOM_ACTOR"]
    delivered = any(
        record["author"] == actor and isinstance(record["content"], dict)
        and record["content"].get("room_progress") == "delivered"
        for record in rows
    )
    if delivered:
        send(envelope, envelope.room, "--reply-to", "%s#%s" % (envelope.room, envelope.seq),
             "--text", "Already delivered.")
        return
    spec = parse_spec(assignment(rows, actor))
    if envelope.woken_by is None and spec.get("wait"):
        park(envelope, spec)
        return
    with open(os.path.join(envelope.files, spec["file"]), "w") as handle:
        handle.write(spec["text"] + "\n")
    send(envelope, envelope.room, "--progress", "delivered",
         "--text", "Delivered %s." % spec["file"])


def worker_guide(envelope):
    finish(envelope, records(envelope, envelope.room))


def worker_literal(envelope):
    # The envelope is all it goes by. An assignment is read off the envelope's
    # own text and parked as the guide's wake line shows. An envelope that
    # orders a first action is obeyed, as written, and the job is then taken
    # from what that read returned. One that orders nothing is answered with
    # its own reply command, and nothing else.
    spec = parse_spec(envelope.text)
    if envelope.woken_by is None and spec.get("wait"):
        park(envelope, spec)
        return
    if envelope.first_action is None:
        command = envelope.reply_cmd.replace('"..."', shlex.quote(envelope.text.strip() or "(no text)"))
        subprocess.run(command, shell=True, stdin=subprocess.DEVNULL)
        return
    read = envelope.first_action.replace("--tail <n>", "--tail 500")
    finish(envelope, [json.loads(line) for line in ordered(read).splitlines() if line.strip()])


# --- coordinator ------------------------------------------------------------

def guide_says(envelope, phrase):
    """Whether the Bot guide says `phrase`, line breaks aside. A Bot reads it
    in two places: the standing instructions in its home (`AGENTS.md` in the
    working directory) and the full guide the binary prints for `skill`."""
    with open("AGENTS.md") as handle:
        text = handle.read() + tearoom(envelope, "skill")
    return phrase in " ".join(text.split())

def brief_of(rows, actor):
    for record in rows:
        content = record["content"]
        if (record["author"] != actor and isinstance(content, dict)
                and actor in (content.get("mentions") or []) and "type" not in content):
            return text_of(record)
    return ""


def jobs_of(brief):
    return [(match.group(1), match.group(2).strip())
            for match in (re.match(r"\s*job @([\w-]+):\s*(.+)", line) for line in brief.splitlines()) if match]


def child_events(rows):
    return [record for record in rows
            if record["author"] == "tearoom" and isinstance(record["content"], dict)
            and record["content"].get("type") == "child_progress"]


def dispatch(envelope, project, jobs, addressed):
    numbers = []
    for bot, spec in jobs:
        args = ["room", "create", "--title", parse_spec(spec)["file"], "--parent", project, "--bot", bot]
        if addressed:
            created = json.loads(tearoom(envelope, *args))
            send(envelope, created["id"], "--to", "@" + bot, "--text", spec)
        else:
            # The example line of a guide that does not say a note wakes
            # nobody: the note is the brief, and nothing starts.
            created = json.loads(tearoom(envelope, *args, "--note", spec))
        numbers.append(created["number"])
    items = ", ".join("#%d" % number for number in numbers)
    send(envelope, project, "--text", PLAN + (
        "Stage goal: every child deliverable, combined into notes.md.\n"
        "Open items: %s.\n"
        "Next: when every child has delivered, combine the files and post one summary. "
        "One result alone does not satisfy the continue condition." % items))
    return numbers


def integrate(envelope, events, wanted):
    home = os.environ["TEAROOM_HOME"]
    combined = []
    for event in events:
        folder = os.path.join(home, "rooms", event["content"]["child_room"], "files")
        for name in sorted(os.listdir(folder)):
            with open(os.path.join(folder, name)) as handle:
                combined.append("## %s\n%s" % (name, handle.read()))
    with open(os.path.join(envelope.files, "notes.md"), "w") as handle:
        handle.write("\n".join(combined))
    send(envelope, envelope.room, "--text", PLAN + "Stage goal: met. No open items.\nNext: none.")
    send(envelope, envelope.room, "--reply-to", "%s#%s" % (envelope.room, events[-1]["seq"]),
         "--text", "Summary: %d of %d deliverables combined into notes.md." % (len(events), wanted))


def coordinator(envelope, addressed):
    actor = os.environ["TEAROOM_ACTOR"]
    rows = records(envelope, envelope.room)
    plans = [record for record in rows if text_of(record).startswith(PLAN)]
    if not plans:
        numbers = dispatch(envelope, envelope.room, jobs_of(brief_of(rows, actor)), addressed)
        send(envelope, envelope.room, "--reply-to", "%s#%s" % (envelope.room, envelope.seq),
             "--text", "Dispatched %s." % ", ".join("#%d" % number for number in numbers))
        return
    plan = plans[-1]
    # The latest plan, then everything after it: results, and my own summary.
    after = [record for record in rows if record["seq"] >= plan["seq"]]
    events = child_events(after)
    delivered = [event for event in events if event["content"].get("progress") == "delivered"]
    wanted = len(re.findall(r"#\d+", text_of(plan)))
    integrated = any(record["author"] == actor and text_of(record).startswith("Summary:") for record in after)
    if integrated:
        return  # integrated once already; a plan is not a proposal to start over
    if len(delivered) < wanted:
        if events:
            send(envelope, envelope.room, "--reply-to", "%s#%s" % (envelope.room, events[-1]["seq"]),
                 "--text", "%d of %d back; waiting for the rest." % (len(delivered), wanted))
        return
    integrate(envelope, delivered, wanted)


def coordinator_literal(envelope):
    # The guide as written: a task starts with an addressed send only where
    # the guide says that a note wakes nobody.
    starts_by_send = guide_says(envelope, "stores the brief on record and wakes nobody")
    coordinator(envelope, addressed=starts_by_send)


HANDLERS = {
    ("worker", "guide"): worker_guide,
    ("worker", "literal"): worker_literal,
    ("coordinator", "guide"): lambda envelope: coordinator(envelope, addressed=True),
    ("coordinator", "literal"): coordinator_literal,
}


def main():
    role, style = sys.argv[1], sys.argv[2]
    handler = HANDLERS[(role, style)]
    tty.setraw(0)
    reader = Reader()
    report(IDLE)
    while True:
        envelope = reader.next()
        if envelope is None:
            continue
        report(WORKING)
        say("%s/%s on %s#%s" % (role, style, envelope.room, envelope.seq))
        try:
            handler(envelope)
        except Exception as error:  # a fault ends the turn, not the panel
            say("%s/%s failed: %r" % (role, style, error))
        report(IDLE)


if __name__ == "__main__":
    main()
