/**
 * Unit tests for WorkspaceRail section ordering and empty/populated states.
 *   node --test src/features/rail/WorkspaceRail.test.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let WorkspaceRail;
let ProjectRow;
let readExpandedProjects;
let saveExpandedProjects;
let readRailTaskView;
let projectRailTasks;
let railTaskRank;
let applyRailOrder;
let reorderKeys;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ WorkspaceRail, ProjectRow, readExpandedProjects, saveExpandedProjects } = await server.ssrLoadModule("/src/features/rail/WorkspaceRail.tsx"));
  ({ readRailTaskView, projectRailTasks, railTaskRank } = await server.ssrLoadModule("/src/features/rail/RailTaskTree.tsx"));
  ({ applyRailOrder, reorderKeys } = await server.ssrLoadModule("/src/features/rail/railOrder.ts"));
});

after(() => server.close());

const renderRail = ({ bots = [], projects = [], selected = { kind: "bot", id: null }, activeTaskId = null, onCollapse } = {}) =>
  renderToStaticMarkup(React.createElement(WorkspaceRail, {
    snapshot: { bots, projects },
    selected,
    activeTaskId,
    agents: [],
    onNavigate: () => {},
    onCreate: () => {},
    onCollapse,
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

test("keeps needsYou tasks visible (even if delivered), sorted first, and never truncated by MAX_FLAT_TASKS", () => {
  const needsTasks = Array.from({ length: 7 }, (_, i) => mkTask({
    id: `need-${i + 1}`, number: i + 1, title: `Need ${i + 1}`,
    status: i === 0 ? "delivered" : "waiting",
    needsYou: [{ reason: "ask" }], openAsks: [{ seq: i + 1, text: "Approve?" }],
  }));
  const nowIso = new Date().toISOString();
  const extraTodos = [
    mkTask({ id: "todo-1", number: 20, title: "Later 1", status: "todo", updated: nowIso }),
    mkTask({ id: "todo-2", number: 21, title: "Later 2", status: "todo", updated: nowIso }),
  ];
  const html = renderRail({
    selected: { kind: "project", id: "proj-1" },
    projects: [{
      id: "proj-1", title: "Core",
      needsYou: needsTasks.map((t) => ({ reason: "ask", seq: t.number })),
      counts: { needsYou: 7, activeWorkers: 0, todo: 2, inProgress: 0, waiting: 6, delivered: 1, canceled: 0 },
      tasks: [...extraTodos, ...needsTasks],
    }],
  });
  assert.match(html, /id="rail-needs"/);
  assert.match(html, /class="rail-count-warn">7<\/span>/);
  const expandedProjectBtn = html.slice(html.indexOf('class="rail-item rail-project-item"'), html.indexOf("</button>", html.indexOf('class="rail-item rail-project-item"')));
  assert.doesNotMatch(expandedProjectBtn, /class="rail-count-warn"/, "expanded project row omits duplicate needs count");
  assert.doesNotMatch(html, /rail-task-subhead/);
  for (const t of needsTasks) {
    assert.ok(html.includes(`data-rail-task-id="${t.id}"`), `expected ${t.id} to be visible`);
  }
  assert.match(html, /\+2 more/);
  assert.ok(html.indexOf('data-rail-task-id="need-7"') < html.indexOf("+2 more"));
  assert.match(html, /class="rail-row-actions"><button type="button" class="rail-row-btn rail-folder-toggle" aria-expanded="true"/);
  assert.doesNotMatch(html, /Actions for Core/);
  assert.doesNotMatch(html, /rail-row-menu-btn/);
});

test("shows working task spinner, omits sub-row avatars and worker counts, and keeps relative time on all rows", () => {
  const nowIso = new Date(Date.now() - 8 * 60_000).toISOString();
  const project = {
    id: "proj-1", title: "Core", needsYou: [],
    counts: { needsYou: 0, activeWorkers: 2, todo: 0, inProgress: 2, waiting: 0, delivered: 0, canceled: 0 },
    tasks: [
      mkTask({ id: "t-work", number: 2, title: "Active work", status: "in_progress", workers: { active: 2, running: 2, settled: 0 }, updated: nowIso }),
      mkTask({ id: "t-idle", number: 1, title: "Paused work", status: "in_progress", workers: { active: 0, settled: 0 }, updated: nowIso }),
      mkTask({ id: "t-todo", number: 3, title: "Later", status: "todo", updated: nowIso }),
    ],
  };
  const html = renderRail({ selected: { kind: "project", id: "proj-1" }, projects: [project] });
  assert.doesNotMatch(html, /rail-count-live/);
  assert.doesNotMatch(html, /rail-count-muted/);
  assert.doesNotMatch(html, /rail-project-spinner/);
  assert.doesNotMatch(html, /rail-task-actors/);
  assert.doesNotMatch(html, /live-dot is-working/);
  assert.doesNotMatch(html, /live-dot is-waking/);
  const sliceRow = (id) => {
    const start = html.indexOf(`data-rail-task-id="${id}"`);
    return html.slice(start, html.indexOf("</div>", start));
  };
  // Working task row has 1 spinner alongside relative time, and no hover action menu.
  const workRow = sliceRow("t-work");
  assert.equal((workRow.match(/spin-icon/g) || []).length, 1);
  assert.doesNotMatch(workRow, /live-dot/);
  assert.doesNotMatch(workRow, /bot-avatar/);
  assert.match(workRow, /class="rail-row-time"[^>]*>8m</);
  assert.doesNotMatch(workRow, /rail-row-actions/);
  assert.doesNotMatch(workRow, /rail-row-menu-btn/);
  const idleRow = sliceRow("t-idle");
  const todoRow = sliceRow("t-todo");
  assert.match(idleRow, /fill="currentColor" stroke="none"/);
  assert.match(idleRow, /class="rail-row-time"[^>]*>8m</);
  assert.match(todoRow, /live-dot is-idle/);
  assert.match(todoRow, /class="rail-row-time"[^>]*>8m</);
  assert.doesNotMatch(idleRow, /spin-icon/);

  const collapsed = renderToStaticMarkup(React.createElement(ProjectRow, {
    project, current: false, expanded: false, onToggle() {}, onSelect() {},
  }));
  assert.match(collapsed, /rail-project-spinner/);
  assert.match(collapsed, /class="rail-row-time"[^>]*>8m</);
  assert.ok(collapsed.indexOf("rail-project-spinner") < collapsed.indexOf("rail-row-time"));
  assert.doesNotMatch(collapsed, /rail-task-spinner/);
  assert.match(collapsed, /rail-row-actions/);
  assert.match(collapsed, /rail-folder-toggle/);
  assert.doesNotMatch(collapsed, /rail-row-menu-btn/);

  const needsCollapsed = renderToStaticMarkup(React.createElement(ProjectRow, {
    project: {
      id: "proj-need", title: "Need",
      tasks: [mkTask({ id: "t-need", needsYou: [{ reason: "ask" }], openAsks: [{ seq: 1, text: "Approve?" }], updated: nowIso })],
    },
    current: false, expanded: false, onToggle() {}, onSelect() {},
  }));
  assert.match(needsCollapsed, /class="rail-item rail-project-item is-needs"/);
  assert.match(needsCollapsed, /live-dot is-needs/);
  assert.match(needsCollapsed, /class="rail-count-warn">1<\/span>/);
  assert.match(needsCollapsed, /class="rail-row-time"[^>]*>8m</);
  assert.ok(needsCollapsed.indexOf("rail-count-warn") < needsCollapsed.indexOf("rail-row-time"));

  const restingCollapsed = renderToStaticMarkup(React.createElement(ProjectRow, {
    project: { id: "proj-rest", title: "Rest", tasks: [mkTask({ id: "t-rest", updated: nowIso })] },
    current: false, expanded: false, onToggle() {}, onSelect() {},
  }));
  assert.match(restingCollapsed, /class="rail-row-time"[^>]*>8m</);
  assert.doesNotMatch(restingCollapsed, /rail-count-muted/);

  const emptyProject = renderToStaticMarkup(React.createElement(ProjectRow, {
    project: { id: "proj-empty", title: "Empty", tasks: [], created: nowIso },
    current: false, expanded: false, onToggle() {}, onSelect() {},
  }));
  assert.match(emptyProject, /class="rail-row-time"[^>]*>8m</);
  assert.doesNotMatch(emptyProject, /rail-row-actions/);
  assert.doesNotMatch(emptyProject, /rail-folder-toggle/);
  assert.doesNotMatch(emptyProject, /rail-row-menu-btn/);
});

test("Bot row renders calm single-line row with persistent relative time alongside indicators and hover menu", () => {
  const readyAt = new Date(Date.now() - 17 * 60_000).toISOString();
  const html = renderRail({
    bots: [
      { id: "bot-work", name: "WorkerBot", status: "working", openAskCount: 0, activeCount: 1, lastActivityAt: readyAt },
      { id: "bot-need", name: "AskBot", status: "working", openAskCount: 1, activeCount: 1, lastActivityAt: readyAt },
      { id: "bot-ready", name: "ReadyBot", status: "ready", openAskCount: 0, activeCount: 0, lastActivityAt: readyAt },
    ],
  });
  assert.doesNotMatch(html, /rail-bot-ask/);
  assert.doesNotMatch(html, /rail-bot-status/);
  // Single-host Needs you section surfaces AskBot at top of rail.
  assert.match(html, /id="rail-needs"[\s\S]*@AskBot/);
  const workBot = html.slice(html.indexOf('data-bot-id="bot-work"'), html.indexOf('data-bot-id="bot-need"'));
  assert.equal((workBot.match(/spin-icon/g) || []).length, 1);
  assert.match(workBot, /class="rail-row-time"[^>]*>17m</);
  assert.ok(workBot.indexOf("rail-bot-indicators") < workBot.indexOf("rail-row-time"));
  assert.doesNotMatch(workBot, /live-dot/);
  assert.doesNotMatch(workBot, /bot-avatar is-working/);
  assert.match(workBot, /Actions for WorkerBot/);

  const needBot = html.slice(html.indexOf('data-bot-id="bot-need"'), html.indexOf('data-bot-id="bot-ready"'));
  assert.match(needBot, /live-dot is-needs/);
  assert.match(needBot, /class="rail-row-time"[^>]*>17m</);
  assert.ok(needBot.indexOf("rail-bot-indicators") < needBot.indexOf("rail-row-time"));
  assert.doesNotMatch(needBot, /spin-icon/);
  assert.doesNotMatch(needBot, /bot-avatar is-needs/);

  const readyBot = html.slice(html.indexOf('data-bot-id="bot-ready"'));
  assert.doesNotMatch(readyBot, /live-dot/);
  assert.doesNotMatch(readyBot, /spin-icon/);
  assert.match(readyBot, /class="rail-row-time"[^>]*>17m</);
});

test("projectRailTasks keeps delivered tasks from the last 24h by default and sorts open tasks before delivered", () => {
  const nowMs = Date.parse("2026-12-19T12:00:00.000Z");
  const isoAt = (offsetMs) => new Date(nowMs + offsetMs).toISOString();
  const hour = 60 * 60 * 1000;
  const project = {
    id: "p-ret",
    title: "Retention",
    tasks: [
      mkTask({ id: "t-done-recent", number: 1, title: "Recent done", status: "delivered", updated: isoAt(-2 * hour) }),
      mkTask({ id: "t-done-boundary", number: 2, title: "Boundary done", status: "delivered", updated: isoAt(-24 * hour) }),
      mkTask({ id: "t-done-old", number: 3, title: "Old done", status: "delivered", updated: isoAt(-24 * hour - 60_000) }),
      mkTask({ id: "t-done-invalid", number: 4, title: "Invalid ts done", status: "delivered", updated: "not-a-date" }),
      mkTask({ id: "t-done-need", number: 5, title: "Old done needs you", status: "delivered", updated: isoAt(-72 * hour), needsYou: [{ reason: "ask" }], openAsks: [{ seq: 5, text: "Check?" }] }),
      mkTask({ id: "t-canceled", number: 6, title: "Canceled", status: "canceled", updated: isoAt(-1000) }),
      mkTask({ id: "t-idle", number: 7, title: "Open idle", status: "todo", updated: isoAt(-48 * hour) }),
      mkTask({ id: "t-work", number: 8, title: "Working", status: "in_progress", workers: { active: 1, running: 1, settled: 0 }, updated: isoAt(-10 * hour) }),
    ],
  };

  assert.equal(railTaskRank(project.tasks[4]), 0);
  assert.equal(railTaskRank(project.tasks[7]), 1);
  assert.equal(railTaskRank(project.tasks[6]), 2);
  assert.equal(railTaskRank(project.tasks[0]), 3);

  const defaultTasks = projectRailTasks(project, false, nowMs);
  assert.deepEqual(
    defaultTasks.map((t) => t.id),
    ["t-done-need", "t-work", "t-idle", "t-done-recent", "t-done-boundary"],
  );

  const allDoneTasks = projectRailTasks(project, true, nowMs);
  assert.deepEqual(
    allDoneTasks.map((t) => t.id),
    ["t-done-need", "t-work", "t-idle", "t-done-recent", "t-done-boundary", "t-done-old", "t-done-invalid"],
  );
});

test("Projects default expanded across navigation unless explicitly collapsed, task view defaults showDone=false with filter icon, and collapse button renders", () => {
  assert.deepEqual(readRailTaskView(), { groupBy: "time", showDone: false });
  const projects = [
    { id: "p-1", title: "Alpha", tasks: [mkTask({ id: "t-a1", number: 1, title: "Alpha work", status: "in_progress" })] },
    { id: "p-2", title: "Beta", tasks: [mkTask({ id: "t-b1", number: 2, title: "Beta work", status: "in_progress" })] },
  ];
  const onProject = renderRail({ selected: { kind: "project", id: "p-1" }, projects, onCollapse: () => {} });
  assert.ok(onProject.includes('data-rail-task-id="t-a1"'), "current project should default expanded");
  assert.ok(onProject.includes('data-rail-task-id="t-b1"'), "other project with tasks should also default expanded");
  assert.match(onProject, /id="rail-collapse-btn"/);
  assert.match(onProject, /M4 6h16M7 12h10M10 18h4/);

  const onBot = renderRail({ selected: { kind: "bot", id: "bot-1" }, projects });
  assert.ok(onBot.includes('data-rail-task-id="t-a1"'), "project stays expanded when navigating to Bot direct chat");
  assert.ok(onBot.includes('data-rail-task-id="t-b1"'), "other project stays expanded when navigating to Bot direct chat");

  const onSettings = renderRail({ selected: { kind: "settings", id: null }, projects });
  assert.ok(onSettings.includes('data-rail-task-id="t-a1"'), "project stays expanded when navigating to Settings");
  assert.ok(onSettings.includes('data-rail-task-id="t-b1"'), "other project stays expanded when navigating to Settings");
});

test("readExpandedProjects and saveExpandedProjects persist boolean map safely and WorkspaceRail respects explicit false", () => {
  const prevWindow = globalThis.window;
  const store = new Map();
  const mockWindow = {
    localStorage: {
      getItem: (k) => (store.has(k) ? store.get(k) : null),
      setItem: (k, v) => { store.set(k, String(v)); },
    },
  };
  try {
    delete globalThis.window;
    assert.deepEqual(readExpandedProjects(), {});
    assert.doesNotThrow(() => saveExpandedProjects({ "local:p-1": false }));

    globalThis.window = mockWindow;
    assert.deepEqual(readExpandedProjects(), {});

    saveExpandedProjects({ "local:p-1": false, "local:p-2": true });
    assert.deepEqual(readExpandedProjects(), { "local:p-1": false, "local:p-2": true });

    const projects = [
      { id: "p-1", title: "Alpha", tasks: [mkTask({ id: "t-a1", number: 1, title: "Alpha work", status: "in_progress" })] },
      { id: "p-2", title: "Beta", tasks: [mkTask({ id: "t-b1", number: 2, title: "Beta work", status: "in_progress" })] },
    ];
    const onBot = renderRail({ selected: { kind: "bot", id: "bot-1" }, projects });
    assert.ok(!onBot.includes('data-rail-task-id="t-a1"'), "explicitly collapsed project stays collapsed on Bot view");
    assert.ok(onBot.includes('data-rail-task-id="t-b1"'), "expanded project stays expanded on Bot view");

    const onProject = renderRail({ selected: { kind: "project", id: "p-1" }, projects });
    assert.ok(!onProject.includes('data-rail-task-id="t-a1"'), "explicitly collapsed project stays collapsed even when selected");
    assert.ok(onProject.includes('data-rail-task-id="t-b1"'), "expanded project stays expanded");

    store.set("tearoom.rail.expandedProjects.v1", JSON.stringify({ ok: false, bad: "no", num: 1 }));
    assert.deepEqual(readExpandedProjects(), { ok: false });

    store.set("tearoom.rail.expandedProjects.v1", "{not-json");
    assert.deepEqual(readExpandedProjects(), {});

    store.set("tearoom.rail.expandedProjects.v1", "[]");
    assert.deepEqual(readExpandedProjects(), {});

    store.set("tearoom.rail.expandedProjects.v1", "null");
    assert.deepEqual(readExpandedProjects(), {});

    globalThis.window = {
      localStorage: {
        getItem: () => { throw new Error("storage blocked"); },
        setItem: () => { throw new Error("storage blocked"); },
      },
    };
    assert.deepEqual(readExpandedProjects(), {});
    assert.doesNotThrow(() => saveExpandedProjects({ "local:p-1": false }));
  } finally {
    if (prevWindow === undefined) delete globalThis.window;
    else globalThis.window = prevWindow;
  }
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
          bots: [
            { id: "bot-1", name: "Ada", openAskCount: 0, activeCount: 0 },
            { id: "bot-remote-only", name: "RemoteOnly", openAskCount: 0, activeCount: 0 },
          ],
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
  assert.match(html, /class="rail-host-tag">Local<\/span><span class="rail-host-sep"/);
  assert.match(html, /class="rail-host-tag">Devbox<\/span><\/button>/);
  const localOnlyRow = html.slice(html.indexOf('data-bot-id="bot-local-only"'), html.indexOf('data-bot-id="bot-1"', html.indexOf('data-bot-id="bot-local-only"')));
  assert.doesNotMatch(localOnlyRow, /rail-host-tag/);
  const remoteOnlyStart = html.indexOf('data-bot-id="bot-remote-only"');
  const remoteOnlyRow = html.slice(remoteOnlyStart, html.indexOf("</button>", remoteOnlyStart));
  assert.doesNotMatch(remoteOnlyRow, /rail-host-tag/);
  assert.match(html, /Staging/);
  assert.match(html, /Offline/);
});

test("ProjectRow supports Label grouping with pulse-ordered collapsible headers, retains done Tasks, and caps per-label length", () => {
  const staleAt = new Date(Date.now() - 26 * 3_600_000).toISOString();
  const project = {
    id: "p-label",
    title: "075 Harness",
    tasks: [
      mkTask({ id: "t-z1", number: 1, title: "Zaoshu 1", status: "in_progress", tags: ["zaoshu"], updated: staleAt }),
      mkTask({ id: "t-z2", number: 2, title: "Zaoshu 2", status: "delivered", tags: ["zaoshu"], updated: staleAt }),
      mkTask({ id: "t-z3", number: 3, title: "Zaoshu 3", status: "delivered", tags: ["zaoshu"], updated: staleAt }),
      mkTask({ id: "t-z4", number: 4, title: "Zaoshu 4", status: "delivered", tags: ["zaoshu"], updated: staleAt }),
      mkTask({ id: "t-z5", number: 5, title: "Zaoshu 5", status: "delivered", tags: ["zaoshu"], updated: staleAt }),
      mkTask({ id: "t-t1", number: 6, title: "Suite 1", status: "in_progress", tags: ["testsuite"], workers: { active: 1, running: 1, settled: 0 } }),
      mkTask({ id: "t-a1", number: 8, title: "Ask 1", status: "waiting", tags: ["alpha"], needsYou: [{ reason: "ask" }], openAsks: [{ seq: 8, text: "Go?" }] }),
      mkTask({ id: "t-u1", number: 7, title: "Misc", status: "delivered", tags: [], updated: staleAt }),
    ],
  };
  const html = renderToStaticMarkup(React.createElement(ProjectRow, {
    project, current: false, expanded: true, taskView: { groupBy: "label", showDone: true },
    onToggle() {}, onSelect() {},
  }));
  const alphaIdx = html.indexOf('data-rail-group="label:alpha"');
  const suiteIdx = html.indexOf('data-rail-group="label:testsuite"');
  const zaoshuIdx = html.indexOf('data-rail-group="label:zaoshu"');
  const untaggedIdx = html.indexOf('data-rail-group="label:__untagged__"');
  assert.ok(alphaIdx > -1 && suiteIdx > -1 && zaoshuIdx > -1 && untaggedIdx > -1);
  assert.ok(alphaIdx < suiteIdx && suiteIdx < zaoshuIdx && zaoshuIdx < untaggedIdx, "label groups order needs -> working -> idle -> untagged");
  assert.match(html, /<button type="button" class="rail-task-subhead" aria-expanded="true">/);
  const projectBtn = html.slice(html.indexOf('class="rail-item rail-project-item"'), html.indexOf("</button>", html.indexOf('class="rail-item rail-project-item"')));
  assert.doesNotMatch(projectBtn, /class="rail-row-time"/, "expanded project row omits duplicate timestamp");
  assert.doesNotMatch(projectBtn, /class="rail-count-warn"/, "expanded project row omits duplicate needs count");
  const zaoshuSubhead = html.slice(zaoshuIdx, html.indexOf("</button>", zaoshuIdx));
  assert.doesNotMatch(zaoshuSubhead, /class="rail-row-time"/, "open label group subhead omits duplicate timestamp");
  const alphaSubhead = html.slice(alphaIdx, html.indexOf("</button>", alphaIdx));
  assert.doesNotMatch(alphaSubhead, /class="rail-count-warn"/, "open label group subhead omits duplicate needs count");
  assert.doesNotMatch(alphaSubhead, /\bis-needs\b/, "open label group subhead does not highlight while leaf row is visible");
  assert.match(html.slice(alphaIdx, suiteIdx), /class="rail-task-item is-needs"/, "lowest visible leaf row lights up");
  assert.match(html.slice(zaoshuIdx, untaggedIdx), /class="rail-row-time"[^>]*>1d</);
  assert.match(html, /rail-task-item is-done/);
  assert.doesNotMatch(html, /class="rail-task-label"/, "leading rail-task-label pill must be removed");
  assert.doesNotMatch(html, /class="rail-task-tag"/, "label-grouped rows should not duplicate the group subhead");
  assert.match(html, /\+1 more/);
});

test("flat recency task rows keep title directly after indicator and reveal first non-empty #tag on hover/focus-visible", () => {
  const project = {
    id: "p-tags",
    title: "Core",
    tasks: [
      mkTask({ id: "t-tagged", number: 1, title: "Fix header", status: "todo", tags: ["  ", "ui", "ux"] }),
      mkTask({ id: "t-untagged", number: 2, title: "Plain task", status: "todo", tags: [] }),
    ],
  };
  const html = renderToStaticMarkup(React.createElement(ProjectRow, {
    project, current: true, expanded: true, taskView: { groupBy: "time", showDone: false },
    onToggle() {}, onSelect() {},
  }));
  const sliceRow = (id) => {
    const start = html.indexOf(`data-rail-task-id="${id}"`);
    return html.slice(start, html.indexOf("</button>", start));
  };
  const taggedRow = sliceRow("t-tagged");
  assert.doesNotMatch(taggedRow, /rail-task-label/);
  assert.match(taggedRow, /<\/span><span class="rail-task-title">Fix header<\/span>/, "title must follow indicator directly");
  const titleIdx = taggedRow.indexOf('<span class="rail-task-title">Fix header</span>');
  const tagIdx = taggedRow.indexOf('<span class="rail-task-tag">#ui</span>');
  assert.ok(titleIdx > -1 && tagIdx > -1 && titleIdx < tagIdx, "#tag must appear after task title");
  assert.doesNotMatch(taggedRow, />#?ux</);
  const untaggedRow = sliceRow("t-untagged");
  assert.doesNotMatch(untaggedRow, /rail-task-label/);
  assert.doesNotMatch(untaggedRow, /rail-task-tag/);
  assert.match(untaggedRow, /<\/span><span class="rail-task-title">Plain task<\/span>/, "untagged title must follow indicator directly");

  const railCss = readFileSync(new URL("../../styles/rail.css", import.meta.url), "utf8");
  assert.match(railCss, /\.rail-task-item\s*\{[^}]*position:\s*relative;/);
  assert.match(railCss, /\.rail-task-tag\s*\{[^}]*opacity:\s*0;[^}]*pointer-events:\s*none;/);
  assert.match(railCss, /\.rail-task-row:hover\s+\.rail-task-item:has\(\.rail-task-tag\)\s+\.rail-row-time,\s*\.rail-task-item:focus-visible:has\(\.rail-task-tag\)\s+\.rail-row-time\s*\{\s*opacity:\s*0;\s*\}/);
  assert.match(railCss, /\.rail-task-row:hover\s+\.rail-task-tag,\s*\.rail-task-item:focus-visible\s+\.rail-task-tag\s*\{\s*opacity:\s*1;\s*\}/);
  assert.match(railCss, /@media\s*\(hover:\s*none\),\s*\(pointer:\s*coarse\)\s*\{[\s\S]*\.rail-task-tag\s*\{\s*display:\s*none;\s*\}/);
});

test("rail ordering reorders keys cleanly, preserves unknown new items, and marks multi-item rows draggable", () => {
  assert.deepEqual(reorderKeys(["a", "b", "c"], "c", "a", "before"), ["c", "a", "b"]);
  assert.deepEqual(reorderKeys(["a", "b", "c"], "a", "b", "after"), ["b", "a", "c"]);
  const ordered = applyRailOrder([{ key: "a" }, { key: "b" }, { key: "c" }], ["c", "stale", "a"]);
  assert.deepEqual(ordered.map((x) => x.key), ["c", "a", "b"]);
  const html = renderRail({
    bots: [
      { id: "b1", name: "Bot 1", openAskCount: 0, activeCount: 0 },
      { id: "b2", name: "Bot 2", openAskCount: 0, activeCount: 0 },
    ],
    projects: [
      { id: "p1", title: "Proj 1", tasks: [], counts: {} },
      { id: "p2", title: "Proj 2", tasks: [], counts: {} },
    ],
  });
  assert.match(html, /class="rail-row rail-bot-row" data-rail-order-kind="bots" data-rail-order-key="local:b1"/);
  assert.match(html, /class="rail-row rail-project-row" data-rail-order-kind="projects"/);
  assert.match(html, /viewBox="100 100 824 824"/);
});
