/**
 * Unit tests for WorkspaceRail section ordering and empty/populated states.
 *   node --test src/features/rail/WorkspaceRail.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let WorkspaceRail;
let ProjectRow;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ WorkspaceRail, ProjectRow } = await server.ssrLoadModule("/src/features/rail/WorkspaceRail.tsx"));
});

after(() => server.close());

const renderRail = ({ bots = [], projects = [], selected = { kind: "bot", id: null } } = {}) =>
  renderToStaticMarkup(React.createElement(WorkspaceRail, {
    snapshot: { bots, projects },
    selected,
    agents: [],
    onNavigate: () => {},
    onCreate: () => {},
  }));

test("renders Bots group above Projects group inside #rail-scroll", () => {
  const html = renderRail({
    bots: [{ id: "bot-1", name: "Ada", openAskCount: 0, activeCount: 0 }],
    projects: [{ id: "proj-1", title: "Core", tasks: [], counts: {} }],
    selected: { kind: "bot", id: "bot-1" },
  });
  const botsIdx = html.indexOf('aria-label="Bots"');
  const projectsIdx = html.indexOf('aria-label="Projects"');
  const settingsIdx = html.indexOf('id="workspace-settings-button"');

  assert.ok(botsIdx > -1, "Bots section should render");
  assert.ok(projectsIdx > -1, "Projects section should render");
  assert.ok(settingsIdx > -1, "Settings footer button should render");
  assert.ok(botsIdx < projectsIdx, "Bots section must appear before Projects section");
  assert.ok(projectsIdx < settingsIdx, "Projects section must appear before Settings footer");
  assert.doesNotMatch(html, /rail-bots-section/);
  assert.equal((html.match(/class="rail-group"/g) || []).length, 2);
});

test("keeps Bots-before-Projects ordering and create controls when both lists are empty", () => {
  const html = renderRail();
  const addBotIdx = html.indexOf('id="add-bot-btn"');
  const addProjectIdx = html.indexOf('id="add-project-btn"');

  assert.ok(addBotIdx > -1, "New Bot trigger should render");
  assert.ok(addProjectIdx > -1, "New Project trigger should render");
  assert.ok(addBotIdx < addProjectIdx, "New Bot trigger must appear before New Project trigger");
});

const mkTask = (over = {}) => ({
  id: "t-1", number: 1, projectId: "proj-1", title: "Task", status: "todo",
  tags: [], assignees: [], openAsks: [], needsYou: [],
  workers: { active: 0, settled: 0 }, ...over,
});

test("keeps needsYou tasks visible (even if delivered), sorted first, and never truncated by MAX_RAIL_TASKS", () => {
  const needsTasks = Array.from({ length: 7 }, (_, i) => mkTask({
    id: `need-${i + 1}`, number: i + 1, title: `Need ${i + 1}`,
    status: i === 0 ? "delivered" : "waiting",
    needsYou: [{ reason: "ask" }], openAsks: [{ seq: i + 1, text: "Approve?" }],
  }));
  const extraTodos = [
    mkTask({ id: "todo-1", number: 20, title: "Later 1", status: "todo" }),
    mkTask({ id: "todo-2", number: 21, title: "Later 2", status: "todo" }),
  ];
  const html = renderRail({
    projects: [{
      id: "proj-1", title: "Core",
      needsYou: needsTasks.map((t) => ({ reason: "ask", seq: t.number })),
      counts: { needsYou: 7, activeWorkers: 0, todo: 2, inProgress: 0, waiting: 6, delivered: 1, canceled: 0 },
      tasks: [...extraTodos, ...needsTasks],
    }],
  });
  assert.match(html, /class="rail-count-warn">7<\/span>/);
  for (const t of needsTasks) {
    assert.ok(html.includes(`data-rail-task-id="${t.id}"`), `expected ${t.id} to be visible`);
  }
  assert.match(html, /\+2 more/);
  assert.ok(html.indexOf('data-rail-task-id="need-7"') < html.indexOf("+2 more"));
});

test("shows working task spinner and distinguishes idle in_progress from todo", () => {
  const project = {
      id: "proj-1", title: "Core", needsYou: [],
      counts: { needsYou: 0, activeWorkers: 2, todo: 0, inProgress: 2, waiting: 0, delivered: 0, canceled: 0 },
      tasks: [
        mkTask({ id: "t-work", number: 2, title: "Active work", status: "in_progress", workers: { active: 2, running: 2, settled: 0 } }),
        mkTask({ id: "t-idle", number: 1, title: "Paused work", status: "in_progress", workers: { active: 0, settled: 0 } }),
        mkTask({ id: "t-todo", number: 3, title: "Later", status: "todo" }),
      ],
    };
  const html = renderRail({ projects: [project] });
  // Parent counts working Tasks, not raw Workers; expanded Tasks show their own spinner.
  assert.match(html, /class="rail-count-live">1<\/span>/);
  assert.doesNotMatch(html, /rail-project-spinner/);
  assert.doesNotMatch(html, /live-dot is-working/);
  assert.doesNotMatch(html, /live-dot is-waking/);
  // Working task row has exactly 1 spinner (in leading indicator) and no live-dot.
  const workRow = html.slice(html.indexOf('data-rail-task-id="t-work"'), html.indexOf('data-rail-task-id="t-idle"'));
  assert.equal((workRow.match(/spin-icon/g) || []).length, 1);
  assert.doesNotMatch(workRow, /live-dot/);
  const idleRow = html.slice(html.indexOf('data-rail-task-id="t-idle"'), html.indexOf('data-rail-task-id="t-todo"'));
  const todoRow = html.slice(html.indexOf('data-rail-task-id="t-todo"'));
  assert.match(idleRow, /fill="currentColor" stroke="none"/);
  assert.match(todoRow, /live-dot is-idle/);
  assert.doesNotMatch(idleRow, /spin-icon/);
  const collapsed = renderToStaticMarkup(React.createElement(ProjectRow, {
    project, current: false, expanded: false, onToggle() {}, onSelect() {}, onNewTask() {}, onDelete() {},
  }));
  assert.match(collapsed, /rail-project-spinner/);
  assert.doesNotMatch(collapsed, /rail-task-spinner/);
});

test("Bot row renders a single indicator per state (spinner only for working, amber dot only for needs)", () => {
  const html = renderRail({
    bots: [
      { id: "bot-work", name: "WorkerBot", status: "working", openAskCount: 0, activeCount: 1 },
      { id: "bot-need", name: "AskBot", status: "working", openAskCount: 1, activeCount: 1 },
    ],
  });
  const workBot = html.slice(html.indexOf('data-bot-id="bot-work"'), html.indexOf('data-bot-id="bot-need"'));
  assert.equal((workBot.match(/spin-icon/g) || []).length, 1);
  assert.doesNotMatch(workBot, /live-dot/);

  const needBot = html.slice(html.indexOf('data-bot-id="bot-need"'));
  assert.match(needBot, /live-dot is-needs/);
  assert.doesNotMatch(needBot, /spin-icon/);
});

test("multi-host rail merges Needs you, Bots, Projects, and unavailable homes with no host switcher", () => {
  const html = renderToStaticMarkup(React.createElement(WorkspaceRail, {
    hosts: [
      {
        key: "local", kind: "local", label: "Local", status: "online",
        snapshot: {
          bots: [
            { id: "bot-1", name: "Ada", openAskCount: 1, activeCount: 0 },
            { id: "bot-local-only", name: "LocalOnly", openAskCount: 0, activeCount: 0 },
          ],
          projects: [{ id: "proj-1", title: "Core", tasks: [], counts: {} }],
        },
      },
      {
        key: "ws-devbox", kind: "remote", label: "Devbox", origin: "http://100.64.0.2:7761", status: "online",
        snapshot: {
          bots: [{ id: "bot-1", name: "Ada", openAskCount: 0, activeCount: 0 }],
          projects: [{
            id: "proj-1", title: "Core", counts: { needsYou: 1 },
            tasks: [mkTask({ id: "t-9", number: 1, title: "Remote check", needsYou: [{ reason: "ask" }], openAsks: [{ seq: 1, text: "Go?" }] })],
          }],
        },
      },
      {
        key: "ws-staging", kind: "remote", label: "Staging", origin: "http://100.64.0.3:7761", status: "offline",
      },
    ],
    selectedHostKey: "ws-devbox",
    selected: { kind: "project", id: "proj-1" },
    agents: [],
    onNavigate: () => {},
    onCreate: () => {},
  }));

  assert.doesNotMatch(html, /host-switcher/);
  const needsIdx = html.indexOf('aria-label="Needs you"');
  const botsIdx = html.indexOf('aria-label="Bots"');
  const projectsIdx = html.indexOf('aria-label="Projects"');
  const unavailIdx = html.indexOf('aria-label="Unavailable servers"');
  assert.ok(needsIdx > -1 && needsIdx < botsIdx && botsIdx < projectsIdx && projectsIdx < unavailIdx);
  assert.match(html, /@Ada/);
  assert.match(html, /#1 Remote check/);
  assert.match(html, /class="rail-host-tag">Local<\/span>/);
  assert.match(html, /class="rail-host-tag">Devbox<\/span>/);
  const localOnlyRow = html.slice(html.indexOf('data-bot-id="bot-local-only"'), html.indexOf('data-bot-id="bot-1"', html.indexOf('data-bot-id="bot-local-only"')));
  assert.doesNotMatch(localOnlyRow, /rail-host-tag/);
  assert.match(html, /Staging/);
  assert.match(html, /Offline/);
});
