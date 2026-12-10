/**
 * Unit tests for the global Home overview projection (`homeSummary.ts`).
 * Uses Node's built-in test runner plus Vite's SSR module loader:
 *   node --test app/ui/src/state/homeSummary.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let buildHomeSummary;
let homeCounts;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  ({ buildHomeSummary, homeCounts } = await server.ssrLoadModule("/src/state/homeSummary.ts"));
});

after(() => server.close());

const baseSnapshot = (over = {}) => ({
  initialized: true,
  home: "/tmp/tearoom",
  serviceError: null,
  workspaceTags: [],
  workerPolicy: { defaultAgent: "pi", allowCustomCommand: false, agents: {} },
  bots: [],
  projects: [],
  runningWakes: [],
  ...over,
});

const baseBot = (over = {}) => ({
  id: "bot-1",
  name: "Lead",
  command: ["pi"],
  directProjectId: "direct-bot-1",
  home: "/tmp/tearoom/bots/bot-1",
  purpose: "Coordinator",
  openAskCount: 0,
  openAsks: [],
  unread: 0,
  attention: "",
  status: null,
  activity: null,
  activeCount: 0,
  ...over,
});

const baseTask = (over = {}) => ({
  id: "task-1",
  number: 1,
  projectId: "proj-1",
  title: "Task",
  description: "",
  status: "todo",
  statusNote: null,
  tags: [],
  assignees: [],
  openAsks: [],
  created: "2026-12-10T01:00:00Z",
  updated: "2026-12-10T01:00:00Z",
  filesDir: "/tmp/tearoom/tasks/task-1/files",
  joinRecipe: "",
  workers: { active: 0, settled: 0, pending: 0, launching: 0, running: 0 },
  botThreads: { working: 0 },
  latestActivity: null,
  needsYou: [],
  ...over,
});

const baseProject = (over = {}) => ({
  id: "proj-1",
  number: 1,
  title: "Alpha",
  bots: [],
  created: "2026-12-10T00:00:00Z",
  filesDir: "/tmp/tearoom/projects/proj-1/files",
  needsYou: [],
  joinRecipe: "",
  counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 },
  tasks: [],
  ...over,
});

test("empty workspace produces allClear and zero counts", () => {
  const snap = baseSnapshot();
  const summary = buildHomeSummary(snap);
  assert.equal(summary.allClear, true);
  assert.deepEqual(summary.needsYou, []);
  assert.deepEqual(summary.running, []);
  assert.deepEqual(summary.recentlyDelivered, []);
  assert.deepEqual(homeCounts(snap), { needs: 0, running: 0 });
});

test("needsYou orders asks ahead of blocked ahead of attention across Tasks and Bots", () => {
  const snap = baseSnapshot({
    bots: [
      baseBot({ id: "b-att", name: "Watcher", attention: "Knock retries exhausted" }),
      baseBot({ id: "b-blk", name: "ShellBot", status: "blocked", activity: "Waiting for sudo" }),
      baseBot({
        id: "b-ask",
        name: "Lead",
        openAskCount: 1,
        openAsks: [{ seq: 3, author: "b-ask", text: "Deploy now?", options: ["Yes", "No"] }],
      }),
    ],
    projects: [
      baseProject({
        id: "p1",
        title: "Alpha",
        tasks: [
          baseTask({
            id: "t-att",
            number: 1,
            projectId: "p1",
            title: "Lost worker",
            updated: "2026-12-10T05:00:00Z",
            needsYou: [{ reason: "attention", text: "Worker lost" }],
          }),
          baseTask({
            id: "t-blk",
            number: 2,
            projectId: "p1",
            title: "Blocked worker",
            updated: "2026-12-10T06:00:00Z",
            needsYou: [{ reason: "blocked", text: "Confirm prompt" }],
          }),
          baseTask({
            id: "t-ask",
            number: 3,
            projectId: "p1",
            title: "Task decision",
            updated: "2026-12-10T07:00:00Z",
            openAsks: [{ seq: 2, author: "b-ask", text: "Pick option A or B", options: ["A", "B"] }],
            needsYou: [{ reason: "ask", seq: 2, text: "Pick option A or B" }],
          }),
        ],
      }),
    ],
  });
  const summary = buildHomeSummary(snap);
  assert.equal(summary.allClear, false);
  assert.deepEqual(
    summary.needsYou.map((item) => [item.key, item.priority]),
    [
      ["task:t-ask", 0],
      ["bot:b-ask", 0],
      ["task:t-blk", 1],
      ["bot:b-blk", 1],
      ["task:t-att", 2],
      ["bot:b-att", 2],
    ],
  );
  const botAsk = summary.needsYou.find((item) => item.key === "bot:b-ask");
  assert.equal(botAsk?.kind === "bot" && botAsk.detail, "Deploy now?");
});

test("running includes advancing Tasks, active Direct Chat Bots, and runningWakes without double-counting activeCount", () => {
  const snap = baseSnapshot({
    bots: [
      // Idle direct session even though activeCount > 0: must NOT appear as a separate Bot row.
      baseBot({ id: "b-idle", name: "Delegator", status: "idle", activeCount: 2 }),
      // Working direct session: appears in Running.
      baseBot({ id: "b-work", name: "Planner", status: "working", activity: "Drafting plan" }),
      // Waking direct session: appears in Running.
      baseBot({ id: "b-wake", name: "Reviewer", unread: 1 }),
    ],
    projects: [
      baseProject({
        id: "p1",
        title: "Alpha",
        tasks: [
          baseTask({
            id: "t-worker",
            number: 1,
            projectId: "p1",
            title: "Build UI",
            status: "in_progress",
            workers: { active: 1, settled: 0, pending: 0, launching: 0, running: 1 },
            latestActivity: { kind: "worker_active", agent: "codex", text: "Editing Shell.tsx", startedMs: 2000, state: "running" },
          }),
          baseTask({
            id: "t-thread",
            number: 2,
            projectId: "p1",
            title: "Side thread",
            status: "in_progress",
            botThreads: { working: 1 },
          }),
        ],
      }),
    ],
    runningWakes: [
      {
        projectId: "p1",
        projectTitle: "Alpha",
        botId: null,
        taskId: null,
        seq: 9,
        occurrence: 1,
        name: "tr-w-9",
        text: "Nightly check",
        startedMs: 5000,
        kind: "worker",
      },
    ],
  });
  const summary = buildHomeSummary(snap);
  assert.deepEqual(
    summary.running.map((item) => item.key),
    ["wake:p1:9:1", "task:t-worker", "bot:b-wake", "bot:b-work", "task:t-thread"],
  );
  assert.deepEqual(homeCounts(snap), { needs: 0, running: 5 });
});

test("recentlyDelivered sorts delivered Tasks newest-first across Projects", () => {
  const snap = baseSnapshot({
    projects: [
      baseProject({
        id: "p1",
        title: "Alpha",
        tasks: [
          baseTask({ id: "t-old", number: 1, projectId: "p1", status: "delivered", updated: "2026-12-10T01:00:00Z" }),
          baseTask({ id: "t-todo", number: 2, projectId: "p1", status: "todo", updated: "2026-12-10T09:00:00Z" }),
        ],
      }),
      baseProject({
        id: "p2",
        title: "Beta",
        tasks: [
          baseTask({
            id: "t-new",
            number: 3,
            projectId: "p2",
            status: "delivered",
            updated: "2026-12-10T02:00:00Z",
            latestActivity: { kind: "worker_done", text: "Done", at: "2026-12-10T08:00:00Z" },
          }),
        ],
      }),
    ],
  });
  const summary = buildHomeSummary(snap);
  assert.equal(summary.allClear, true);
  assert.deepEqual(
    summary.recentlyDelivered.map((item) => [item.task.id, item.projectTitle]),
    [
      ["t-new", "Beta"],
      ["t-old", "Alpha"],
    ],
  );
});
