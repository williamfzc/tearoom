/**
 * Regression tests for Task Side Peek header hierarchy, Goal disclosure, and Bot status strips.
 *   node --test src/features/tasks/TaskInspector.test.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let TaskBotThreads;
let TaskHeading;
let TaskMeta;
let TaskOverview;
let TaskDetailSections;
let ActiveWorkers;
let TaskWorkers;
let TaskWaitStrip;
let cacheAttachmentPreview;
let extractLinks;
let TaskLinks;
let FilePreviewDrawer;

before(async () => {
  if (!globalThis.location) {
    globalThis.location = { protocol: "tauri:", hostname: "localhost" };
  }
  if (!globalThis.window) {
    globalThis.window = {
      __TAURI_INTERNALS__: { invoke() {} },
      matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
      addEventListener() {},
      removeEventListener() {},
      localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    };
  }
  if (!globalThis.document) {
    globalThis.document = {
      documentElement: {
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
      },
    };
  }
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ TaskBotThreads, TaskHeading } = await server.ssrLoadModule("/src/features/tasks/TaskInspector.tsx"));
  ({ TaskMeta } = await server.ssrLoadModule("/src/features/tasks/TaskMeta.tsx"));
  ({ TaskOverview, TaskDetailSections } = await server.ssrLoadModule("/src/features/tasks/TaskDetailSections.tsx"));
  ({ ActiveWorkers, TaskWorkers } = await server.ssrLoadModule("/src/features/tasks/ActiveWorkers.tsx"));
  ({ TaskWaitStrip } = await server.ssrLoadModule("/src/features/tasks/TaskWaitStrip.tsx"));
  ({ cacheAttachmentPreview } = await server.ssrLoadModule("/src/components/Attachments.tsx"));
  ({ extractLinks } = await server.ssrLoadModule("/src/features/tasks/linkExtract.ts"));
  ({ TaskLinks } = await server.ssrLoadModule("/src/features/tasks/TaskLinks.tsx"));
  ({ FilePreviewDrawer } = await server.ssrLoadModule("/src/components/MediaPreview.tsx"));
});

after(() => server.close());

const noop = () => {};
const noopAsync = async () => true;

const sampleBots = [
  { id: "bot-pi", name: "pi", directProjectId: "proj-direct-pi" },
  { id: "bot-codex", name: "codex", directProjectId: "proj-direct-codex" },
];

const sampleTask = {
  id: "task-13",
  number: 13,
  title: "Refactor Task Side Peek header",
  description: "First line of goal\nSecond line of goal\nThird line makes it expandable",
  status: "in_progress",
  assignees: ["bot-pi"],
  tags: ["design", "ux"],
  workspace: "/Users/me/workspace/tearoom",
  workspaceBranch: "main",
  files: [],
  openAsks: [],
};

test("TaskInspector groups static metadata and Goal above live Bot strips and tabs", () => {
  const src = readFileSync(fileURLToPath(new URL("./TaskInspector.tsx", import.meta.url)), "utf8");
  const heroIdx = src.indexOf('className="peek-hero"');
  const metaIdx = src.indexOf("<TaskMeta ");
  const goalIdx = src.indexOf("<TaskOverview ");
  const decisionsIdx = src.indexOf("<TaskDecisions ");
  const workersIdx = src.indexOf("<ActiveWorkers ");
  const waitIdx = src.indexOf("<TaskWaitStrip ");
  const botIdx = src.indexOf("<TaskBotThreads ");
  const sectionsIdx = src.indexOf("<TaskDetailSections ");
  assert.ok(heroIdx >= 0 && metaIdx > heroIdx, "meta strip follows hero title");
  assert.ok(goalIdx > metaIdx, "Goal sits directly below meta strip");
  assert.ok(decisionsIdx > goalIdx && workersIdx > decisionsIdx && waitIdx > workersIdx && botIdx > waitIdx,
    "live/attention strips sit below Goal instead of splitting static metadata");
  assert.ok(sectionsIdx > botIdx, "tabs sit below live strips");
});

test("TaskMeta renders Status with leading status icon, unified Assigned/Tags tokens, and Workspace branch badge", () => {
  const html = renderToStaticMarkup(
    React.createElement(TaskMeta, {
      task: sampleTask,
      bots: sampleBots,
      status: noopAsync,
      assign: noopAsync,
      unassign: noopAsync,
      addTag: noopAsync,
      removeTag: noopAsync,
      workspace: noopAsync,
      openWorkspace: noop,
    }),
  );
  assert.match(html, /class="status-select select-trigger"[\s\S]*?select-trigger-icon/);
  assert.match(html, /class="assignee-pill"[^>]*><span>@pi<\/span>/);
  assert.match(html, /class="task-tag-pill"[^>]*><span>#design<\/span>/);
  assert.match(html, /class="task-workspace-badge is-branch"[^>]*>main<\/span>/);
});

test("TaskOverview uses SVG disclosure chevron and separates preview from collapse label", () => {
  const html = renderToStaticMarkup(React.createElement(TaskOverview, { task: sampleTask }));
  assert.match(html, /class="task-overview-summary"/);
  assert.match(html, /class="disclosure-chevron task-overview-chevron"/);
  assert.match(html, /class="task-overview-preview">First line of goal<\/span>/);
  assert.match(html, /class="task-overview-collapse-label">Hide goal<\/span>/);
  assert.match(html, /class="task-overview-full"/);
});

test("TaskBotThreads hides idle warm sessions and renders only active, queued, or Needs-you strips", () => {
  const idleHtml = renderToStaticMarkup(
    React.createElement(TaskBotThreads, {
      bots: sampleBots,
      onBotTerminal: noop,
      sessions: [
        { bot: "bot-pi", live: true, status: "idle", activity: "", unread: 0, attention: "", queued: false },
        { bot: "bot-codex", live: true, status: "done", unread: 0 },
      ],
    }),
  );
  assert.equal(idleHtml, "");

  const queuedHtml = renderToStaticMarkup(
    React.createElement(TaskBotThreads, {
      bots: sampleBots,
      onBotTerminal: noop,
      sessions: [
        { bot: "bot-pi", live: true, status: "idle", unread: 0, queued: true },
      ],
    }),
  );
  assert.match(queuedHtml, /data-task-bot="bot-pi"[\s\S]*?class="task-bot-queued"[^>]*>Queued<\/span>/);
});

test("TaskBotThreads renders working strip with spinner and direct click trigger without duplicate button, while Needs-you keeps Open terminal", () => {
  const html = renderToStaticMarkup(
    React.createElement(TaskBotThreads, {
      bots: sampleBots,
      onBotTerminal: noop,
      sessions: [
        { bot: "bot-pi", live: true, status: "working", activity: "bash: npm test", unread: 0 },
        { bot: "bot-codex", live: true, status: "working", attention: "Needs approval", unread: 0 },
      ],
    }),
  );
  assert.match(
    html,
    /data-task-bot="bot-pi"><button type="button" data-drawer-trigger="true" class="task-bot-trigger"[^>]*aria-label="Open @pi terminal"[\s\S]*?class="spin-icon task-bot-spinner"[\s\S]*?class="direct-cue"/,
  );
  assert.doesNotMatch(html, /class="terminal-trigger"/);
  assert.match(
    html,
    /class="task-bot-row is-needs" data-task-bot="bot-codex"><div class="task-bot-trigger is-static">[\s\S]*?<div class="task-bot-actions"><button type="button" data-drawer-trigger="true" class="secondary"[^>]*>Open terminal<\/button><\/div><\/div>/,
  );
});

test("Direct Manipulation: TaskHeading is directly clickable for inline rename, and TaskWorkspace clicks path directly without Open button", () => {
  const titleHtml = renderToStaticMarkup(React.createElement(TaskHeading, { task: sampleTask, onSave: noopAsync }));
  assert.match(titleHtml, /<h1 class="peek-title" id="peek-title"><button type="button" class="editable-title peek-title-trigger" title="Click to rename Task">Refactor Task Side Peek header<\/button><\/h1>/);

  const desktopMeta = renderToStaticMarkup(React.createElement(TaskMeta, {
    task: sampleTask, bots: sampleBots, status: noopAsync, assign: noopAsync, unassign: noopAsync, workspace: noopAsync, openWorkspace: noop,
  }));
  assert.match(desktopMeta, /<button type="button" class="task-workspace-path is-clickable"[^>]*aria-label="Open Task workspace \/Users\/me\/workspace\/tearoom"/);
  assert.doesNotMatch(desktopMeta, /aria-label="Open Task workspace">Open<\/button>/);
  assert.match(desktopMeta, /aria-label="Edit Task workspace">Edit<\/button>/);

  const webMeta = renderToStaticMarkup(React.createElement(TaskMeta, {
    task: sampleTask, bots: sampleBots, status: noopAsync, assign: noopAsync, unassign: noopAsync, workspace: noopAsync,
  }));
  assert.match(webMeta, /<button type="button" class="task-workspace-path is-clickable"[^>]*aria-label="Edit Task workspace \/Users\/me\/workspace\/tearoom"/);
  assert.doesNotMatch(webMeta, /task-workspace-actions/);
});

test("Direct Manipulation: active TaskWorkers body opens terminal directly and keeps Stop separate, and running TaskWaitStrip clicks header directly", () => {
  const workersHtml = renderToStaticMarkup(React.createElement(TaskWorkers, {
    workers: [{ id: "w-9", state: "running", command: ["pi"], prompt_seq: 4, panelActivity: "running tests" }],
    records: [{ seq: 4, content: { prompt: "Audit direct manipulation" } }],
    onTerminal: noop,
    mutate: noopAsync,
  }));
  assert.match(workersHtml, /<button type="button" data-drawer-trigger="true" class="worker-row-trigger"[^>]*aria-label="Open pi worker terminal"[\s\S]*?class="direct-cue"/);
  assert.doesNotMatch(workersHtml, /terminal-trigger/);
  assert.match(workersHtml, /<span class="worker-row-actions"><button class="danger-btn" type="button">Stop<\/button><\/span>/);

  const waitHtml = renderToStaticMarkup(React.createElement(TaskWaitStrip, {
    projectId: "proj-1",
    bots: sampleBots,
    waitingWake: { seq: 7, text: "Wait for CI", schedule: { every: 60 }, running: { name: "w-ci", occurrence: 1 } },
    onWakeTerminal: noop,
    onRefresh: noopAsync,
    onError: noop,
  }));
  assert.match(waitHtml, /<button type="button" data-drawer-trigger="true" class="wait-strip-head is-clickable"[^>]*aria-label="Open Wait terminal"[\s\S]*?live-dot is-working[\s\S]*?class="direct-cue"/);
  assert.doesNotMatch(waitHtml, /terminal-trigger/);
  assert.match(waitHtml, />Run now<\/button><button type="button" class="secondary">Cancel wait<\/button>/);
});

test("desktop pairing keeps blocked Worker status and Stop without a terminal action", () => {
  const workers = [{ id: "w-9", state: "running", panelStatus: "blocked", command: ["pi"] }];
  const banner = renderToStaticMarkup(React.createElement(ActiveWorkers, { task: { needsYou: [] }, workers }));
  const rows = renderToStaticMarkup(React.createElement(TaskWorkers, { workers, records: [], mutate: noopAsync }));
  assert.match(banner, /Blocked terminal/);
  assert.match(banner, /on the desktop/);
  assert.match(rows, />Stop<\/button>/);
  assert.doesNotMatch(banner + rows, /data-drawer-trigger|direct-cue/);
});

test("TaskInspector binds Composer defaultAskReply to the latest open Ask", () => {
  const src = readFileSync(fileURLToPath(new URL("./TaskInspector.tsx", import.meta.url)), "utf8");
  assert.match(src, /resolveActiveOpenAsk\(task\.openAsks,\s*\{\s*defaultSide:\s*"last"\s*\}\)/);
  assert.match(src, /defaultAskReply=\{defaultAskReply\}/);
});

test("TaskDetailSections renders inline image thumbnail in pending note card using cached preview", () => {
  const imgAtt = { file: "files/task-shot.png", name: "task-shot.png", mime: "image/png", size: 64, sha256: "xyz" };
  cacheAttachmentPreview("task", sampleTask.id, imgAtt.file, "data:image/png;base64,AAAA");
  const html = renderToStaticMarkup(React.createElement(TaskDetailSections, {
    task: sampleTask,
    links: { tasks: [] },
    records: [],
    workers: [],
    bots: sampleBots,
    onReply: noop,
    mutate: noopAsync,
    renderFiles: () => null,
    pendingNotes: [{ key: "n-1", text: "", attachments: [imgAtt] }],
  }));
  assert.match(html, /class="timeline-item timeline-message is-owner is-pending"/);
  assert.match(html, /class="attachment-inline-thumb"[^>]*aria-label="Preview task-shot\.png"/);
  assert.match(html, /src="data:image\/png;base64,AAAA"/);
  assert.doesNotMatch(html, /class="timeline-body"/);

  const src = readFileSync(fileURLToPath(new URL("./TaskInspector.tsx", import.meta.url)), "utf8");
  assert.match(src, /attachments:\s*attachments as AttachmentRef\[\]/);
  assert.match(src, /attachments:\s*item\.attachments/);
});

test("extractLinks deduplicates Goal and Record URLs, keeps Markdown labels, and tracks sources", () => {
  const description = "See [Tearoom Docs](https://example.com/docs) and https://example.com/plain.";
  const records = [
    { seq: 2, author: "bot-pi", at: "2026-12-19T00:00:00Z", content: { text: "Dup https://example.com/docs and [https://example.com/bare](https://example.com/bare)" } },
    { seq: 5, author: "owner", at: "2026-12-19T00:01:00Z", content: { ask: { text: "Check https://en.wikipedia.org/wiki/Rust_(programming_language)." } } },
    { seq: 6, author: "bot-codex", at: "2026-12-19T00:02:00Z", content: { text: "```sh\ncurl https://ignored.example.com/in-code\n```" } },
  ];
  const links = extractLinks(description, records);
  assert.equal(links.length, 4);
  const docs = links.find((l) => l.url === "https://example.com/docs");
  assert.ok(docs);
  assert.equal(docs.title, "Tearoom Docs");
  assert.equal(docs.count, 2);
  assert.equal(docs.firstSeq, 2);
  assert.equal(docs.lastSeq, 2);
  assert.equal(docs.sources.length, 2);
  const bare = links.find((l) => l.url === "https://example.com/bare");
  assert.ok(bare);
  assert.equal(bare.title, undefined);
  const wiki = links.find((l) => l.url === "https://en.wikipedia.org/wiki/Rust_(programming_language)");
  assert.ok(wiki);
  assert.equal(links.some((l) => l.url.includes("ignored.example.com")), false);
});

test("TaskDetailSections renders Links tab count and TaskLinks renders safe cards with source jump and browser link", () => {
  const records = [
    { seq: 12, author: "bot-pi", at: "2026-12-19T00:00:00Z", content: { text: "Ref [Spec](https://example.com/spec)" } },
  ];
  const sectionHtml = renderToStaticMarkup(React.createElement(TaskDetailSections, {
    task: sampleTask,
    links: { tasks: [] },
    records,
    workers: [],
    bots: sampleBots,
    onReply: noop,
    onOpenFile: noop,
    mutate: noopAsync,
    renderFiles: () => null,
  }));
  assert.match(sectionHtml, /id="task-tab-3"[^>]*>Links 1<\/button>/);
  assert.match(sectionHtml, /id="task-panel-3"/);

  const extracted = extractLinks(sampleTask.description, records);
  const linksHtml = renderToStaticMarkup(React.createElement(TaskLinks, {
    taskId: sampleTask.id,
    links: extracted,
    bots: sampleBots,
    onJumpToSeq: noop,
    onOpenFile: noop,
  }));
  assert.match(linksHtml, /class="link-card-title">Spec<\/span>/);
  assert.match(linksHtml, /class="link-source-btn"[^>]*>@pi · e12<\/button>/);
  assert.match(linksHtml, /<a class="link-open-btn" href="https:\/\/example\.com\/spec" target="_blank" rel="noopener noreferrer"/);

  const drawerHtml = renderToStaticMarkup(React.createElement(FilePreviewDrawer, {
    target: {
      scope: "link",
      id: sampleTask.id,
      file: "https://example.com/spec",
      url: "https://example.com/spec",
      title: "Spec",
      domain: "example.com",
      description: "Summary text",
      sourceLabel: "@pi · e12",
    },
    full: false,
    onToggleFull: noop,
    onClose: noop,
  }));
  assert.match(drawerHtml, /class="preview-card link-preview-card"/);
  assert.match(drawerHtml, /Summary text/);
  assert.match(drawerHtml, /href="https:\/\/example\.com\/spec" target="_blank" rel="noopener noreferrer">Open in browser<\/a>/);
  assert.doesNotMatch(drawerHtml, /<iframe/);
});
