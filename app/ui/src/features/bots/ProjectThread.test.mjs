/**
 * Unit tests for Direct Chat (ProjectThread) timeline ordering, docked open-ask
 * panel (ThreadAskDock), session-reset collapsing, minimap turns, and single scrollbar CSS.
 *
 * Run with: node --test src/features/bots/ProjectThread.test.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let ThreadRecords;
let ThreadAskDock;
let resolveActiveAskIndex;
let WorkingStrip;
let WakeCard;
let BotStatus;
let buildThreadTimeline;
let buildMinimapTurns;
let reconcilePendingMessages;
let ComposerReplyBar;
let AttachmentLinks;
let cacheAttachmentPreview;
let isInlineImageAttachment;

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
  ({ ThreadRecords, WorkingStrip, WakeCard, buildThreadTimeline, buildMinimapTurns } = await server.ssrLoadModule(
    "/src/features/bots/ProjectThread.tsx",
  ));
  ({ ThreadAskDock, resolveActiveAskIndex } = await server.ssrLoadModule(
    "/src/features/bots/ThreadAskDock.tsx",
  ));
  ({ BotStatus } = await server.ssrLoadModule("/src/features/bots/BotDirectPage.tsx"));
  ({ reconcilePendingMessages } = await server.ssrLoadModule("/src/state/sendMode.ts"));
  ({ ComposerReplyBar } = await server.ssrLoadModule("/src/components/Composer.tsx"));
  ({ AttachmentLinks, cacheAttachmentPreview, isInlineImageAttachment } = await server.ssrLoadModule("/src/components/Attachments.tsx"));
});

after(() => server.close());

const rec = (seq, author, text, extra = {}) => ({
  scope: "project",
  scope_id: "p-direct",
  seq,
  author,
  at: `2026-12-12T06:${String(seq).padStart(2, "0")}:00.000Z`,
  content: { text, ...extra },
});

const resetRec = (seq, bot = "bot-1") => ({
  scope: "project",
  scope_id: "p-direct",
  seq,
  author: "owner",
  at: `2026-12-12T06:${String(seq).padStart(2, "0")}:00.000Z`,
  content: { type: "session_reset", bot },
});

const baseProject = (over = {}) => ({
  id: "p-direct",
  number: 0,
  title: "pi",
  bots: ["bot-1"],
  created: "2026-12-12T06:00:00.000Z",
  filesDir: "/tmp/p-direct",
  needsYou: [],
  joinRecipe: "",
  counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 },
  tasks: [],
  botSessions: [],
  openAsks: [],
  openWakes: [],
  queuedMessages: [],
  ...over,
});

const bots = [{ id: "bot-1", name: "pi" }];

test("buildThreadTimeline keeps the latest open ask at the end of the timeline", () => {
  const records = [
    rec(1, "owner", "First message"),
    rec(2, "bot-1", "Earlier reply"),
    rec(3, "owner", "Follow-up question"),
    rec(4, "bot-1", "Which option do you prefer?", { ask: { options: ["A", "B"] }, mentions: ["owner"] }),
  ];
  const openAsks = [{ seq: 4, author: "bot-1", text: "Which option do you prefer?", options: ["A", "B"] }];

  const timeline = buildThreadTimeline(records, openAsks);
  assert.deepEqual(
    timeline.map((item) => ({ seq: item.record.seq, kind: item.kind })),
    [
      { seq: 1, kind: "record" },
      { seq: 2, kind: "record" },
      { seq: 3, kind: "record" },
      { seq: 4, kind: "ask" },
    ],
  );
});

test("buildThreadTimeline keeps an earlier open ask in its original chronological slot without duplicates", () => {
  const records = [
    rec(1, "owner", "Kickoff"),
    rec(2, "bot-1", "Approve deploy?", { ask: { options: ["Yes", "No"] }, mentions: ["owner"] }),
    rec(3, "bot-1", "Still running checks while you decide."),
  ];
  const openAsks = [{ seq: 2, author: "bot-1", text: "Approve deploy?", options: ["Yes", "No"] }];

  const timeline = buildThreadTimeline(records, openAsks);
  assert.deepEqual(
    timeline.map((item) => ({ seq: item.record.seq, kind: item.kind })),
    [
      { seq: 1, kind: "record" },
      { seq: 2, kind: "ask" },
      { seq: 3, kind: "record" },
    ],
  );
});

test("buildThreadTimeline drops leading resets, collapses consecutive resets, and preserves resets after asks", () => {
  const records = [
    resetRec(1),
    rec(2, "bot-1", "Need a decision", { ask: { options: ["Go"] }, mentions: ["owner"] }),
    resetRec(3),
    resetRec(4),
    rec(5, "owner", "Continuing after reset"),
  ];
  const openAsks = [{ seq: 2, author: "bot-1", text: "Need a decision", options: ["Go"] }];

  const timeline = buildThreadTimeline(records, openAsks);
  assert.deepEqual(
    timeline.map((item) => ({ seq: item.record.seq, kind: item.kind })),
    [
      { seq: 2, kind: "ask" },
      { seq: 4, kind: "record" },
      { seq: 5, kind: "record" },
    ],
  );
});

test("buildMinimapTurns includes open asks in chronological order and skips session resets", () => {
  const records = [
    rec(1, "owner", "Start"),
    resetRec(2),
    rec(3, "bot-1", "", { ask: { questions: [{ question: "Pick a branch?" }] }, mentions: ["owner"] }),
  ];
  const openAsks = [{ seq: 3, author: "bot-1", text: "", questions: [{ question: "Pick a branch?" }] }];
  const timeline = buildThreadTimeline(records, openAsks);
  const turns = buildMinimapTurns(timeline, new Map([["bot-1", "pi"]]));

  assert.deepEqual(
    turns.map(({ seq, title, preview }) => ({ seq, title, preview })),
    [
      { seq: 1, title: "You", preview: "Start" },
      { seq: 3, title: "pi", preview: "Pick a branch?" },
    ],
  );
});

const renderThread = (project, records) => renderToStaticMarkup(React.createElement(ThreadRecords, {
  timeline: buildThreadTimeline(records, project.openAsks),
  project,
  members: bots,
  names: new Map(bots.map((bot) => [bot.id, bot.name])),
  links: { tasks: [] },
  recordMap: new Map(records.map((record) => [record.seq, record])),
  composer: { current: null },
  act: async () => true,
}));

test("ThreadRecords renders open asks as normal chronological Records with a clickable Needs your answer meta and no inline DecisionCard", () => {
  const records = [
    rec(1, "owner", "History message one"),
    rec(2, "bot-1", "History message two"),
    rec(3, "bot-1", "Ready to ship?", { ask: { options: ["Ship", "Hold"] }, mentions: ["owner"] }),
  ];
  const project = baseProject({
    openAsks: [{ seq: 3, author: "bot-1", text: "Ready to ship?", options: ["Ship", "Hold"] }],
  });

  const html = renderThread(project, records);
  const firstHistoryIndex = html.indexOf("History message one");
  const secondHistoryIndex = html.indexOf("History message two");
  const askRecordIndex = html.indexOf('data-seq="3"');

  assert.ok(firstHistoryIndex >= 0, "first history message should render");
  assert.ok(secondHistoryIndex > firstHistoryIndex, "second history message should follow first");
  assert.ok(askRecordIndex > secondHistoryIndex, "open ask record must stay in its chronological slot");
  assert.equal((html.match(/data-seq="3"/g) || []).length, 1, "ask record must not be rendered twice");
  assert.equal(html.includes('class="decision-card"'), false, "timeline must not render inline DecisionCard");
  assert.equal(html.includes('class="thread-questions"'), false, "timeline must not render inline ask wrapper");
  assert.match(html, /class="record-ask-link"[^>]*>.*Needs your answer<\/button>/, "open ask record should show clickable Needs your answer meta");
});

test("resolveActiveAskIndex tracks active seq and clamps cleanly when openAsks shrinks", () => {
  const asks = [
    { seq: 42, author: "bot-1", text: "First?" },
    { seq: 50, author: "bot-1", text: "Second?" },
    { seq: 70, author: "bot-1", text: "Third?" },
  ];
  assert.equal(resolveActiveAskIndex([], null, 0), -1);
  assert.equal(resolveActiveAskIndex(asks, null, 0), 0);
  assert.equal(resolveActiveAskIndex(asks, 50, 0), 1);
  // After e50 is answered/skipped, fallbackIndex 1 advances to e70 (now index 1)
  assert.equal(resolveActiveAskIndex([asks[0], asks[2]], 50, 1), 1);
  // After e70 is answered/skipped, fallbackIndex 1 clamps to index 0 (e42)
  assert.equal(resolveActiveAskIndex([asks[0]], 70, 1), 0);
});

test("ThreadAskDock renders docked DecisionCard without duplicate header, with multi-ask pager, jump button, and collapse mode", () => {
  const records = [
    rec(42, "bot-1", "First question?", { ask: { options: ["A", "B"] }, mentions: ["owner"] }),
    rec(50, "bot-1", "Second question?", { ask: { options: ["C", "D"] }, mentions: ["owner"] }),
    rec(70, "bot-1", "Third question?", { ask: { options: ["E", "F"] }, mentions: ["owner"] }),
  ];
  const openAsks = [
    { seq: 42, author: "bot-1", text: "First question?", options: ["A", "B"] },
    { seq: 50, author: "bot-1", text: "Second question?", options: ["C", "D"] },
    { seq: 70, author: "bot-1", text: "Third question?", options: ["E", "F"] },
  ];
  const common = {
    project: "p-direct",
    recordMap: new Map(records.map((r) => [r.seq, r])),
    names: new Map([["bot-1", "pi"]]),
    links: { tasks: [] },
    act: async () => true,
    onJump: () => {},
  };

  // Empty openAsks renders nothing
  assert.equal(renderToStaticMarkup(React.createElement(ThreadAskDock, { ...common, openAsks: [] })), "");

  // Single ask: no pager, no duplicate decision-head, has Jump to e42 and Skip
  const singleHtml = renderToStaticMarkup(React.createElement(ThreadAskDock, { ...common, openAsks: [openAsks[0]] }));
  assert.match(singleHtml, /class="ask-dock"/);
  assert.match(singleHtml, /Needs your answer/);
  assert.equal(singleHtml.includes('class="decision-head"'), false, "docked DecisionCard must hide redundant header");
  assert.equal(singleHtml.includes('class="ask-dock-pager"'), false, "single ask should not render pager");
  assert.match(singleHtml, />Jump to e42<\/button>/);
  assert.match(singleHtml, /data-ask-seq="42"/);
  assert.equal(singleHtml.includes('data-seq="42"'), false, "docked DecisionCard must not duplicate timeline data-seq");
  assert.match(singleHtml, />Skip<\/button>/);

  // Multi ask with activeSeq = 50: renders 2 / 3 pager and e50 question
  const multiHtml = renderToStaticMarkup(React.createElement(ThreadAskDock, { ...common, openAsks, activeSeq: 50 }));
  assert.match(multiHtml, /class="ask-dock-progress"[^>]*>2 \/ 3<\/span>/);
  assert.match(multiHtml, />Jump to e50<\/button>/);
  assert.match(multiHtml, /Second question\?/);
  assert.match(multiHtml, /aria-label="Previous question"/);
  assert.match(multiHtml, /aria-label="Next question"/);

  // Collapsed state: single compact bar with count, no DecisionCard body
  const collapsedHtml = renderToStaticMarkup(React.createElement(ThreadAskDock, { ...common, openAsks, expanded: false }));
  assert.match(collapsedHtml, /class="ask-dock is-collapsed"/);
  assert.match(collapsedHtml, /class="ask-dock-collapsed"[^>]*aria-expanded="false"/);
  assert.match(collapsedHtml, /class="ask-dock-count">3<\/span>/);
  assert.equal(collapsedHtml.includes('class="decision-card'), false);
});

test("Single scrollbar CSS: hides native .thread-records scrollbar when .thread-minimap is visible and prevents outer thread scrollbars", () => {
  const format6 = readFileSync(fileURLToPath(new URL("../../../format6.css", import.meta.url)), "utf8");
  assert.match(format6, /\.format-view:has\(\.thread-view\)\s*\{\s*overflow:\s*hidden;\s*\}/);
  assert.match(format6, /\.project-workspace\.is-thread\s*\{[^}]*overflow:\s*hidden;/);
  assert.match(format6, /\.thread-timeline:has\(\.thread-minimap\)\s+\.thread-records\s*\{\s*scrollbar-width:\s*none;\s*\}/);
  assert.match(format6, /\.thread-timeline:has\(\.thread-minimap\)\s+\.thread-records::-webkit-scrollbar\s*\{\s*display:\s*none;\s*width:\s*0;\s*height:\s*0;\s*\}/);
});

test("ThreadRecords renders an answered ask inline as a normal record with Answered metadata", () => {
  const records = [
    rec(1, "owner", "History message one"),
    rec(2, "bot-1", "Ready to ship?", { ask: { options: ["Ship", "Hold"] }, mentions: ["owner"] }),
    rec(3, "owner", "Ship", { reply_to: 2 }),
  ];
  const project = baseProject({ openAsks: [] });

  const html = renderThread(project, records);
  assert.equal(html.includes('class="decision-card"'), false);
  assert.equal(html.includes('class="thread-questions"'), false);
  assert.match(html, /data-seq="2"[\s\S]*Answered/);
});

test("ThreadRecords labels skipped asks as Skipped and never guesses Answered without an owner reply_to", () => {
  const skippedRecords = [
    rec(2, "bot-1", "Ready to ship?", { ask: { options: ["Ship", "Hold"] }, mentions: ["owner"] }),
    rec(3, "owner", "Skipped", { reply_to: 2, quiet: true, ask_action: "skip" }),
  ];
  const skippedHtml = renderThread(baseProject({ openAsks: [] }), skippedRecords);
  assert.match(skippedHtml, /data-seq="2"[\s\S]*<p class="record-meta">Skipped<\/p>/);
  assert.doesNotMatch(skippedHtml, /<p class="record-meta">Answered<\/p>/);

  const unresolvedRecords = [
    rec(2, "bot-1", "Ready to ship?", { ask: { options: ["Ship", "Hold"] }, mentions: ["owner"] }),
    rec(3, "owner", "Unrelated message without reply_to"),
  ];
  const unresolvedHtml = renderThread(baseProject({ openAsks: [] }), unresolvedRecords);
  assert.doesNotMatch(unresolvedHtml, /<p class="record-meta">Answered<\/p>/);
  assert.doesNotMatch(unresolvedHtml, /<p class="record-meta">Skipped<\/p>/);
});

test("Direct Manipulation: WorkingStrip is a direct data-drawer-trigger button with trailing cue, and BotDirectPage exposes standalone terminal icon without menu duplicate", () => {
  const stripHtml = renderToStaticMarkup(React.createElement(WorkingStrip, {
    projectId: "p-direct",
    names: new Map([["bot-1", "pi"]]),
    onTerminal: () => {},
    sessions: [{ bot: "bot-1", live: true, status: "working", activityTrail: ["bash: make test"], unread: 0 }],
  }));
  assert.match(stripHtml, /<button type="button" data-drawer-trigger="true" class="working-strip is-clickable is-working"[^>]*aria-label="Open @pi terminal"/);
  assert.match(stripHtml, /class="direct-cue"/);

  const statusHtml = renderToStaticMarkup(React.createElement(BotStatus, {
    bot: { id: "bot-1", name: "pi", directProjectId: "p-direct", status: "blocked", live: true, unread: 0, threads: [] },
    project: baseProject({ botSessions: [{ bot: "bot-1", live: true, status: "blocked", unread: 0 }] }),
    onTerminal: () => {},
  }));
  assert.match(statusHtml, /<button type="button" data-drawer-trigger="true" class="state-pill is-compact is-clickable is-needs"/);

  const pageSrc = readFileSync(fileURLToPath(new URL("./BotDirectPage.tsx", import.meta.url)), "utf8");
  const headActionsMatch = pageSrc.match(/<div className="head-actions">([\s\S]*?)<\/div>/);
  assert.ok(headActionsMatch, "expected .head-actions in BotDirectPage");
  assert.match(headActionsMatch[1], /className="icon-button"\s+data-drawer-trigger\s+title="Open terminal \(⌘J\)"\s+aria-label="Open terminal"/);
  assert.match(headActionsMatch[1], /<Icon name="terminal" \/>/);
  assert.ok(
    headActionsMatch[1].indexOf('aria-label="Open terminal"') < headActionsMatch[1].indexOf("<BotMenu"),
    "expected standalone terminal button before BotMenu",
  );
  assert.doesNotMatch(pageSrc, /head-term-btn/);
  assert.doesNotMatch(pageSrc, /item\("Open terminal", "terminal"/);
  assert.match(pageSrc, /event\.key\.toLowerCase\(\) !== "j"/);
  assert.match(pageSrc, /showSchedules && onOpenSettings && <DropdownMenu\.Separator/);
});

test("Direct Manipulation: running WakeCard clicks the label to open terminal without a separate terminal-trigger", () => {
  const html = renderToStaticMarkup(React.createElement(WakeCard, {
    project: "p-direct",
    wake: { seq: 12, schedule: { every: 300 }, running: { name: "w-1", occurrence: 2 } },
    act: async () => true,
    onWakeTerminal: () => {},
  }));
  assert.match(html, /<button type="button" data-drawer-trigger="true" class="wake-label is-clickable"[^>]*aria-label="Open Wake e12 terminal"/);
  assert.match(html, /live-dot is-working/);
  assert.match(html, /class="direct-cue"/);
  assert.doesNotMatch(html, /terminal-trigger/);
  assert.match(html, /aria-label="Cancel Wake e12"[^>]*>Cancel<\/button>/);
});

test("ThreadRecords renders zero duplicate message when poll delivers owner record before send ack sets settledSeq", () => {
  const records = [
    rec(10, "owner", "Earlier message"),
    rec(11, "owner", "Fresh send"),
  ];
  const pending = [{ key: "k-1", text: "Fresh send", baselineSeq: 10 }];
  const visiblePending = reconcilePendingMessages(pending, records);
  const project = baseProject();
  const html = renderToStaticMarkup(React.createElement(ThreadRecords, {
    timeline: buildThreadTimeline(records, project.openAsks),
    visiblePending,
    project,
    members: bots,
    names: new Map(bots.map((bot) => [bot.id, bot.name])),
    links: { tasks: [] },
    recordMap: new Map(records.map((record) => [record.seq, record])),
    composer: { current: null },
    act: async () => true,
  }));
  assert.equal((html.match(/Fresh send/g) || []).length, 1, "message should appear once without optimistic duplicate");
  assert.equal(html.includes("is-pending"), false, "matched unsettled pending item must not render");
});

test("ThreadRecords renders zero duplicate message when poll delivers attachment-only owner record before send ack", () => {
  const att = { file: "shot.png", name: "shot.png", mime: "image/png", size: 42, sha256: "abc" };
  const records = [
    rec(10, "owner", "Earlier message"),
    rec(11, "owner", "", { attachments: [att] }),
  ];
  const pending = [{ key: "k-att", text: "", attachmentCount: 1, baselineSeq: 10 }];
  const visiblePending = reconcilePendingMessages(pending, records);
  const project = baseProject();
  const html = renderToStaticMarkup(React.createElement(ThreadRecords, {
    timeline: buildThreadTimeline(records, project.openAsks),
    visiblePending,
    project,
    members: bots,
    names: new Map(bots.map((bot) => [bot.id, bot.name])),
    links: { tasks: [] },
    recordMap: new Map(records.map((record) => [record.seq, record])),
    composer: { current: null },
    act: async () => true,
  }));
  assert.equal((html.match(/data-seq="11"/g) || []).length, 1, "attachment record should render once");
  assert.equal(html.includes("is-pending"), false, "matched unsettled attachment-only pending item must not render");
});

test("ComposerReplyBar renders explicit dismissible Ask reply chip and distinguishes manual reply", () => {
  const askHtml = renderToStaticMarkup(React.createElement(ComposerReplyBar, {
    reply: {
      source: "ask",
      target: { seq: 42, author: "bot-1", name: "pi", excerpt: "Ship to staging first?" },
    },
    onDismiss: () => {},
  }));
  assert.match(askHtml, /class="composer-reply is-ask"/);
  assert.match(askHtml, /data-reply-source="ask"/);
  assert.match(askHtml, /data-reply-seq="42"/);
  assert.match(askHtml, />Replying to Ask e42<\/span>/);
  assert.match(askHtml, />Ship to staging first\?<\/span>/);
  assert.match(askHtml, /aria-label="Dismiss Ask e42 reply"/);

  const manualHtml = renderToStaticMarkup(React.createElement(ComposerReplyBar, {
    reply: {
      source: "manual",
      target: { seq: 10, author: "bot-1", name: "pi", excerpt: "Earlier note" },
    },
    onDismiss: () => {},
  }));
  assert.match(manualHtml, /class="composer-reply"/);
  assert.match(manualHtml, /data-reply-source="manual"/);
  assert.match(manualHtml, />Replying to @pi<\/span>/);
  assert.match(manualHtml, /aria-label="Cancel reply"/);

  const threadSrc = readFileSync(fileURLToPath(new URL("./ProjectThread.tsx", import.meta.url)), "utf8");
  assert.match(threadSrc, /defaultAskReply=\{defaultAskReply\}/);
  assert.match(threadSrc, /activeSeq=\{activeAsk\?\.seq \?\? null\}/);
});

test("ThreadRecords renders inline cached image thumbnail in pending card without Attachment placeholder and preserves file chips for non-images", () => {
  const imgAtt = { file: "files/shot.png", name: "shot.png", mime: "image/png", size: 42, sha256: "abc" };
  const svgAtt = { file: "files/icon.svg", name: "icon.svg", mime: "image/svg+xml", size: 12, sha256: "def" };
  const txtAtt = { file: "files/note.txt", name: "note.txt", mime: "text/plain", size: 8, sha256: "ghi" };
  assert.equal(isInlineImageAttachment(imgAtt), true);
  assert.equal(isInlineImageAttachment(svgAtt), false);
  assert.equal(isInlineImageAttachment(txtAtt), false);
  const dataUrl = "data:image/png;base64,iVBORw0KGgo=";
  cacheAttachmentPreview("project", "p-direct", imgAtt.file, dataUrl);

  const project = baseProject();
  const pendingHtml = renderToStaticMarkup(React.createElement(ThreadRecords, {
    timeline: [],
    visiblePending: [{ key: "k-img", text: "", attachments: [imgAtt, txtAtt], baselineSeq: 0 }],
    project,
    members: bots,
    names: new Map(bots.map((bot) => [bot.id, bot.name])),
    links: { tasks: [] },
    recordMap: new Map(),
    composer: { current: null },
    act: async () => true,
  }));
  assert.match(pendingHtml, /class="record-card is-owner is-pending"/);
  assert.match(pendingHtml, /class="attachment-inline-thumb"[^>]*aria-label="Preview shot\.png"/);
  assert.match(pendingHtml, /class="attachment-inline-thumb-img" src="data:image\/png;base64,iVBORw0KGgo="/);
  assert.match(pendingHtml, /class="file-chip attachment-link">note\.txt<\/button>/);
  assert.doesNotMatch(pendingHtml, />Attachment</);

  const linksHtml = renderToStaticMarkup(React.createElement(AttachmentLinks, {
    scope: "project",
    id: "p-direct",
    refs: [svgAtt],
  }));
  assert.match(linksHtml, /class="file-chip attachment-link">icon\.svg<\/button>/);
  assert.doesNotMatch(linksHtml, /attachment-inline-thumb/);
});

