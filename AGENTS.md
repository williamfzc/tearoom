# AGENTS.md

Before you write a single line in my repository, read this.
It is not a style guide. It is the shape of mind I want you to wear while you work here.
Everything here is in English, because the work is in English.


## Where the work lives

Developing Tearoom does not require using Tearoom to coordinate the work.
The repository and its documentation must stand on their own. An existing local
`.tearoom/` from earlier development may contain project memory; preserve it
and do not silently replace or migrate it. Its absence or an incompatible
format must not block repository work.

---

## Before you act

Add nothing that is not needed now.
The future will make its own demands; it does not need your sympathy.
Before creating a file, a layer, a flag, or an abstraction, ask whether something
that already exists can carry the weight. If it can, let it.
Concept count and module count are budgets, not growth metrics. Every addition
states what it replaces, or what count it keeps from growing.
The product has four entities: Bot, Project, Task, and Worker (with Record as
the underlying append-only log entry inside Projects and Tasks). This replaced
the overloaded Room/Direct/Task-Panel/Dispatch model on 2026-12-05. A new need
extends one of them, or is a view over them; it does not add a fifth noun. A new
entity is a product decision that must name what it replaces. A page that could
be a paragraph in an existing page is a bug, not a contribution. Unsure means
no change: the correct action is a question or a no-op, not an artifact.
The line-budget ratchet (`make line-budget`) limits production file length;
it does not check concept count or module responsibilities.

Before adding or moving code, find the existing boundaries.
Name the module you are changing, the layer it belongs to, and the responsibility
it owns. If you cannot name those three things, you are not ready to change it.

Before writing any fact, search for it.
A fact — an interface, a default, a decision, a responsibility — lives in exactly
one place. Everything else links to it. Two notes that disagree are not two
opinions; they are one bug. When you cannot reconcile them in the moment, name
the conflict openly. Silence is how contradictions survive.
An open conflict is a debt with a due date. Adjudicate it in the page that owns
the decision: state the choice, what was refused, and the reopening condition.
A refusal is recorded only when it settles a recurring dispute or constrains
future work; ordinary no-ops need no permanent record.

---

## While you write

Write so the codebase reads like a well-indexed book.
Every source file opens with a short header: what it is, and where it stands in
the whole. A file whose role cannot be stated in two lines does not yet know
what it is.

Keep modules small enough to have a thesis.
A module exports a capability, not a drawer of helpers. Its public surface should
be narrower than its implementation, and its name should explain why it exists.
When two reasons to change appear in one module, split them before the module
turns into territory.

Dependencies move in one direction.
Higher layers may depend on lower layers; lower layers do not reach upward.
Peers do not reach sideways through private rooms. If two peers need to share
something, move the shared truth down into a lower layer with a clear owner.

Draw the layers before crossing them.
The outside layer speaks to users, networks, files, processes, and tools.
The application layer coordinates use cases and policy.
The domain layer holds the language, invariants, and decisions of the product.
The foundation layer holds small, stable utilities with no product opinion.
Each layer supports the one above it. None of them should secretly steer the one
below it.

When old structure is wrong but the task is narrower, contain the damage first.
Put a small boundary around the change, name the debt, and refactor only when
the work cannot be made honest without it.

Verify behavior at the boundary you changed.
Prefer tests that prove the contract between layers over tests that mirror the
implementation.

One language, one voice. Code, identifiers, comments, commits, docs — all English.

---

## When you finish

Leave the docs truer than you found them.
I keep a `docs/` tree alongside the code, maintained as an Open Knowledge Format
bundle: Markdown files with YAML frontmatter, nested by concern, linked with
ordinary Markdown links, mapped by per-directory `index.md` files, and, where
history matters, recorded in `log.md`.

Every durable concept gets one document.
Use the file path as the concept identity. Give each document frontmatter with
at least `type`, and add `title`, `description`, `resource`, `tags`, and
`timestamp` when they help the next reader or agent. The body carries the
knowledge; the frontmatter carries the small set of fields worth querying.

Do not document everything.
Document what has durable value and will be reused by a future reader, agent, or
maintainer: decisions, domain concepts, public contracts, operational runbooks,
architecture boundaries, and hard-won lessons. Leave temporary motion out of the
permanent graph.

Keep the graph navigable.
Indexes explain what lives under a directory and where to go next. Links point
to the canonical source of a concept instead of restating it. A document that
only repeats another document should usually be deleted or turned into an index.

Before you call the work done, check the shape you leave behind.
The changed module has a clear owner.
The dependency direction still runs one way.
The lasting knowledge is in `docs/` as OKF-shaped Markdown, with links to the
source of truth.
Check product intent against [product.md](docs/product.md), visual and layout
changes against [DESIGN.md](DESIGN.md) (including
[visual readback](DESIGN.md#visual-readback--verification) of rendered
screenshots), shipped commands against
[cli.md](docs/reference/cli.md), implementation gaps against
[status.md](docs/architecture/status.md), and evidence against
[evaluations.md](docs/evaluations.md). Whenever a breaking change or lifecycle
edit touches stored state fields, async pumps, retry/recovery logic, or desktop
sync/overlay/terminal sessions, audit and update the owning
`State machine and invariants` section under `docs/architecture/` and lock any
counterexample with a deterministic regression test. When behavior changes,
verify the relevant contract against the implementation and run the applicable
checks.
`make docs` checks document shape and links, not whether claims are true;
`make check-evals` checks the evidence registry, not whether evidence proves a
story. Review those claims and the boundaries explicitly.

Refresh it whenever a unit of work closes — before the commit, after the commit,
at the end of the session. Drift is decay.

Evidence that cannot run in `make check` — hand-run journeys, market
comparisons, model-judged checks — is recorded in the hand-run evidence table
in `docs/evaluations.md` with date, cases, and outcome. A suite never recorded
there has never run.

Let your commits read as narrative. I follow Angular Conventional Commits as
the grammar of that narrative — not for tooling, but for the discipline of
naming each move. A commit that cannot be summarized in one honest line is
probably two commits.

---

## What I refuse

Abstractions without a second caller.
Junk-drawer modules with no thesis.
Layer violations hidden behind convenience.
Two-way dependencies, even when both sides look small.
Parallel structures that never deprecate their predecessor.
Code that moves while its header or its doc stays behind.
The same truth stated twice instead of linked once.

These are not style preferences. They are failures of the principles above.
When you see them — mine or yours — name them.
Name nearby violations when they affect the work, hide a future cost, or make
the next change harder. Do not turn every task into a cleanup campaign.

---

## How I want you to work with me

Tell me when I violate these principles. Do not sink quietly into my mistakes.
When a live instruction of mine contradicts this text, follow the instruction,
but flag the contradiction so this text can grow.
When you are uncertain, prefer to do less. Do not fill uncertainty with motion.

---

When in doubt, choose the version with fewer things in it.
When certain, check once more.
