/**
 * Unit tests for the Project Board grouping and disclosure rules.
 *
 * app/ui has no test runner, so this uses Node's built-in test runner plus
 * Vite's SSR module loader (both already installed) and needs no config:
 *   node --test src/features/projects/ProjectBoard.test.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let ProjectBoard;
let ProjectWorkspace;
let boardGroupPlan;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  ({ ProjectBoard, boardGroupPlan } = await server.ssrLoadModule("/src/features/projects/ProjectBoard.tsx"));
  ({ ProjectWorkspace } = await server.ssrLoadModule("/src/features/projects/ProjectWorkspace.tsx"));
});

after(() => server.close());

// An active worker keeps each row on the SSR-safe path: the idle LiveTime
// clock is client-only, and TaskSignal skips it while a worker is running.
const task = (over = {}) => ({
  id: "t", number: 1, title: "Task", status: "todo", tags: [], needsYou: [],
  workers: { active: 1 }, ...over,
});
const filters = (over = {}) => ({ query: "", status: "all", tag: "all", needs: false, ...over });
const plan = (tasks, over) => boardGroupPlan(tasks, filters(over));
const group = (result, key) => result.groups.find((item) => item.key === key);
const render = (tasks) => renderToStaticMarkup(React.createElement(ProjectBoard, {
  project: { id: "project-1", title: "Project" }, tasks, bots: [], activeTaskId: null,
}));
const openGroups = (html) => (html.match(/<details class="task-group" open="">/g) || []).length;

test("a board with only finished Tasks shows recent Done and keeps Canceled collapsed", () => {
  const html = render([
    task({ id: "done-1", title: "Shipped", status: "delivered" }),
    task({ id: "canceled-1", title: "Dropped", status: "canceled" }),
  ]);
  assert.equal(openGroups(html), 1);
  assert.match(html, /<span>Done 1<\/span>/);
  assert.match(html, /<span>Canceled 1<\/span>/);
});

test("an idle board shows the All clear panel without a duplicate Create Task button", () => {
  const html = render([task({ id: "done-1", status: "delivered" })]);
  assert.match(html, /All clear — no active Tasks\./);
  assert.doesNotMatch(html, />Create [Tt]ask<\/button>/);
});

test("an open Task keeps the idle panel away and caps default Done preview at 5", () => {
  const html = render([
    task({ id: "todo-1", number: 1, title: "Open", status: "todo" }),
    ...[2, 3, 4, 5, 6, 7].map((n) => task({ id: `done-${n}`, number: n, title: `Shipped ${n}`, status: "delivered" })),
  ]);
  assert.doesNotMatch(html, /All clear/);
  assert.equal(openGroups(html), 2);
  assert.match(html, /<span>To do 1<\/span>/);
  assert.match(html, /Show 1 more/);
});

test("a project with no Tasks keeps the existing empty state", () => {
  const html = render([]);
  assert.match(html, /No Tasks yet/);
  assert.doesNotMatch(html, /All clear/);
});

test("filter bar stays hidden by default even at 5+ Tasks and renders when opened", () => {
  const many = [1, 2, 3, 4, 5].map((n) => task({ id: `t-${n}`, number: n, title: `Task ${n}` }));
  const collapsed = render(many);
  assert.doesNotMatch(collapsed, /class="task-filters"/);
  const expanded = renderToStaticMarkup(React.createElement(ProjectBoard, {
    project: { id: "proj-1", title: "Alpha", tasks: many },
    tasks: many,
    bots: [],
    activeTaskId: null,
    filtersOpen: true,
  }));
  assert.match(expanded, /class="task-filters"/);
});

test("the default plan shows recent Done (limit 5), collapses Canceled, and marks the board idle", () => {
  const result = plan([
    task({ id: "done-1", status: "delivered" }),
    task({ id: "canceled-1", status: "canceled" }),
  ]);
  assert.equal(group(result, "delivered").defaultOpen, true);
  assert.equal(group(result, "delivered").defaultLimit, 5);
  assert.equal(group(result, "delivered").forceOpen, false);
  assert.equal(group(result, "canceled").defaultOpen, false);
  assert.equal(group(result, "canceled").forceOpen, false);
  assert.equal(result.idle, true);
});

test("an open Task keeps the board out of the idle state", () => {
  const result = plan([task({ id: "todo-1", status: "todo" }), task({ id: "done-1", status: "delivered" })]);
  assert.equal(result.idle, false);
  assert.equal(group(result, "todo").defaultOpen, true);
});

test("a Needs-you Task counts as active work for the idle panel", () => {
  const result = plan([
    task({ id: "ask-1", needsYou: [{ reason: "ask" }] }),
    task({ id: "done-1", status: "delivered" }),
  ]);
  assert.equal(result.idle, false);
  assert.equal(group(result, "needs").rows.length, 1);
});

test("the Delivered status filter forces Done open", () => {
  const result = plan([
    task({ id: "done-1", status: "delivered" }),
    task({ id: "canceled-1", status: "canceled" }),
  ], { status: "delivered" });
  assert.equal(group(result, "delivered").forceOpen, true);
  assert.equal(group(result, "delivered").defaultOpen, true);
  assert.equal(result.idle, false);
});

test("the Canceled status filter forces Canceled open", () => {
  const result = plan([task({ id: "canceled-1", status: "canceled" })], { status: "canceled" });
  assert.equal(group(result, "canceled").forceOpen, true);
  assert.equal(result.idle, false);
});

test("a query that only matches Done forces Done open", () => {
  const result = plan([
    task({ id: "done-1", title: "Release notes", status: "delivered" }),
    task({ id: "canceled-1", title: "Old idea", status: "canceled" }),
  ], { query: "release" });
  assert.equal(group(result, "delivered").forceOpen, true);
  assert.equal(group(result, "canceled").forceOpen, false);
  assert.equal(result.idle, true);
});

test("a query matching open and finished work forces Done open but not idle", () => {
  const result = plan([
    task({ id: "todo-1", title: "Release plan", status: "todo" }),
    task({ id: "done-1", title: "Release notes", status: "delivered" }),
  ], { query: "release" });
  assert.equal(group(result, "delivered").forceOpen, true);
  assert.equal(result.idle, false);
});

test("a tag filter that matches Canceled forces Canceled open", () => {
  const result = plan([task({ id: "canceled-1", status: "canceled", tags: ["legacy"] })], { tag: "legacy" });
  assert.equal(group(result, "canceled").forceOpen, true);
});

test("a query with no matches leaves finished groups closed", () => {
  const result = plan([task({ id: "done-1", title: "Shipped", status: "delivered" })], { query: "zzz" });
  assert.equal(result.visible.length, 0);
  assert.equal(group(result, "delivered").forceOpen, false);
  assert.equal(result.idle, false);
});

test("openAsks without needsYou entries still places a Task in Needs you (shared with WorkspaceRail)", () => {
  const result = plan([
    task({ id: "ask-only", status: "waiting", needsYou: [], openAsks: [{ seq: 4, text: "Approve?" }] }),
  ]);
  assert.equal(group(result, "needs").rows.length, 1);
  assert.equal(group(result, "waiting").rows.length, 0);
  assert.equal(result.idle, false);
});

test("TaskRow renders up to 3 tags as native button pills without nested buttons and collapses overflow into +N", () => {
  const untagged = render([task({ id: "t-plain", number: 1, title: "Plain", tags: [] })]);
  assert.doesNotMatch(untagged, /class="task-row-tags"/);

  const tagged = render([task({ id: "t-tags", number: 2, title: "Tagged", tags: ["ui", "tags", "board"] })]);
  assert.match(tagged, /<div class="task-row[^"]*"[^>]*data-task-id="t-tags"/);
  assert.match(tagged, /<button type="button" class="task-row-hit"/);
  assert.doesNotMatch(tagged, /role="button"/);
  assert.match(tagged, /class="task-row-tags"/);
  assert.match(tagged, /<button type="button" class="task-tag-pill"[^>]*>#ui<\/button>/);
  assert.match(tagged, /<button type="button" class="task-tag-pill"[^>]*>#tags<\/button>/);
  assert.match(tagged, /<button type="button" class="task-tag-pill"[^>]*>#board<\/button>/);
  assert.doesNotMatch(tagged, /is-more/);

  const overflow = render([
    task({ id: "t-many", number: 3, title: "Many", tags: ["a", "b", "c", "d", "e"] }),
  ]);
  assert.match(overflow, /<button type="button" class="task-tag-pill"[^>]*>#a<\/button>/);
  assert.match(overflow, /<button type="button" class="task-tag-pill"[^>]*>#b<\/button>/);
  assert.match(overflow, /<button type="button" class="task-tag-pill"[^>]*>#c<\/button>/);
  assert.doesNotMatch(overflow, />#d<\/button>/);
  assert.match(overflow, /class="task-tag-pill is-more" title="#d, #e">\+2<\/span>/);
});

test("ProjectBoard no longer renders the top tag track strip even with 2+ open tags", () => {
  const multi = render([
    task({ id: "t-idle", number: 1, status: "todo", tags: ["infra"], workers: { active: 0 } }),
    task({ id: "t-work", number: 2, status: "in_progress", tags: ["ui"], workers: { active: 1, running: 1 } }),
    task({ id: "t-need", number: 3, status: "waiting", tags: ["ux"], needsYou: [{ reason: "ask" }], workers: { active: 0 } }),
  ]);
  assert.doesNotMatch(multi, /project-track-strip/);
  assert.doesNotMatch(multi, /track-pill/);
  assert.doesNotMatch(multi, /data-track-tag=/);
});

test("boardGroupPlan groups by tag with open tags first, Untagged last, and Canceled collapsed", () => {
  const sample = [
    task({ id: "t1", number: 1, status: "delivered", tags: ["backend"] }),
    task({ id: "t2", number: 2, status: "in_progress", tags: ["ui", "ux"] }),
    task({ id: "t3", number: 3, status: "todo", tags: [] }),
    task({ id: "t4", number: 4, status: "canceled", tags: ["ui"] }),
  ];
  const result = boardGroupPlan(sample, filters(), "tag");
  assert.equal(result.idle, false);
  assert.deepEqual(
    result.groups.map((g) => [g.key, g.label, g.rows.map((r) => r.id)]),
    [
      ["ui", "#ui", ["t2"]],
      ["backend", "#backend", ["t1"]],
      ["__untagged__", "Untagged", ["t3"]],
      ["canceled", "Canceled", ["t4"]],
    ],
  );
  assert.equal(group(result, "ui").defaultOpen, true);
  assert.equal(group(result, "canceled").defaultOpen, false);

  const html = renderToStaticMarkup(React.createElement(ProjectBoard, {
    project: { id: "project-1", title: "Project" }, tasks: sample, bots: [], activeTaskId: null, groupBy: "tag",
  }));
  assert.match(html, /<span>#ui 1<\/span>/);
  assert.match(html, /<span>#backend 1<\/span>/);
  assert.match(html, /<span>Untagged 1<\/span>/);
  assert.match(html, /<span>Canceled 1<\/span>/);
});

test("boardGroupPlan groups by assignee using bot names and supports flat None mode", () => {
  const bots = [{ id: "bot-a", name: "neon" }];
  const sample = [
    task({ id: "t1", number: 1, status: "delivered", assignees: ["bot-a"] }),
    task({ id: "t2", number: 2, status: "todo", assignees: [] }),
    task({ id: "t3", number: 3, status: "canceled", assignees: ["bot-a"] }),
  ];
  const byAssignee = boardGroupPlan(sample, filters(), "assignee", bots);
  assert.deepEqual(
    byAssignee.groups.map((g) => [g.key, g.label, g.rows.map((r) => r.id)]),
    [
      ["bot-a", "@neon", ["t1"]],
      ["__unassigned__", "Unassigned", ["t2"]],
      ["canceled", "Canceled", ["t3"]],
    ],
  );

  const flat = boardGroupPlan(sample, filters(), "none", bots);
  assert.equal(flat.groups[0].hideHeader, true);
  assert.deepEqual(flat.groups[0].rows.map((r) => r.id), ["t2", "t1"]);
  const flatHtml = renderToStaticMarkup(React.createElement(ProjectBoard, {
    project: { id: "project-1", title: "Project" }, tasks: sample, bots, activeTaskId: null, groupBy: "none",
  }));
  assert.match(flatHtml, /task-group-flat/);
  assert.doesNotMatch(flatHtml, /<span>Tasks 2<\/span>/);
});

test("ProjectWorkspace omits progress counter, simplifies Project menu, and places Group by before Filter", () => {
  const tasks = [1, 2, 3, 4, 5].map((n) => task({ id: `t-${n}`, number: n, title: `Task ${n}`, status: "delivered" }));
  const html = renderToStaticMarkup(React.createElement(ProjectWorkspace, {
    project: { id: "p-1", number: 1, title: "self-evo", bots: [], created: "", projectDir: "", filesDir: "", needsYou: [], joinRecipe: "", counts: { todo: 0, inProgress: 0, waiting: 0, delivered: 5, canceled: 0 }, tasks },
    bots: [{ id: "b-1", name: "neon" }],
    activeTaskId: null,
  }));
  assert.doesNotMatch(html, /project-progress/);
  assert.doesNotMatch(html, /\d+\/\d+ done/);
  const groupIdx = html.indexOf('aria-label="Group tasks"');
  const filterIdx = html.indexOf('aria-label="Filter Tasks"');
  assert.ok(groupIdx > 0 && filterIdx > groupIdx, "expected Group by button before Filter button");

  const workspaceSrc = readFileSync(fileURLToPath(new URL("./ProjectWorkspace.tsx", import.meta.url)), "utf8");
  assert.match(workspaceSrc, />\s*Edit description\s*</);
  assert.doesNotMatch(workspaceSrc, /Add description/);
  assert.doesNotMatch(workspaceSrc, /Add schedule/);
});
