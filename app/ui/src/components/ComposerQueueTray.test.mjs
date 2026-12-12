/**
 * Unit tests for ComposerQueueTray empty, active, metadata, and paused states.
 *   node --test src/components/ComposerQueueTray.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let ComposerQueueTray;
let steerQueuedMessages;
let reconcilePendingQueue;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ ComposerQueueTray, steerQueuedMessages } = await server.ssrLoadModule("/src/components/ComposerQueueTray.tsx"));
  ({ reconcilePendingQueue } = await server.ssrLoadModule("/src/state/sendMode.ts"));
});

after(() => server.close());

const noop = () => {};

const makeItem = (overrides = {}) => ({
  id: "msg-1",
  scopeType: "project",
  scopeId: "proj-1",
  author: "owner",
  targetBots: ["bot-1"],
  content: { text: "Check the state machine invariants" },
  position: 1,
  paused: false,
  created: "2026-12-12T10:00:00Z",
  updated: "2026-12-12T10:00:00Z",
  ...overrides,
});

const render = (props) =>
  renderToStaticMarkup(
    React.createElement(ComposerQueueTray, {
      scope: "project",
      scopeId: "proj-1",
      items: [],
      onSendNow: noop,
      onEdit: noop,
      onCancel: noop,
      onResume: noop,
      ...props,
    }),
  );

test("renders nothing when the queue is empty", () => {
  assert.equal(render({ items: [] }), "");
});

test("pending queue entries remain visible but cannot be acted on", () => {
  const markup = render({ items: [makeItem()], pendingIds: new Set(["msg-1"]) });
  assert.match(markup, /Check the state machine invariants/);
  assert.equal((markup.match(/disabled=""/g) || []).length, 3);
});

test("queue reconciliation deduplicates poll-before-ack and drained items while preserving identical twins 1-to-1", () => {
  const first = makeItem({ id: "qm-1" });
  const second = makeItem({ id: "project-send-2" });
  const pending = [
    { item: first, confirmed: true, baselineSeq: 1, baselineQueueIds: [] },
    { item: second, confirmed: false, baselineSeq: 1, baselineQueueIds: [] },
  ];
  assert.deepEqual(reconcilePendingQueue(pending, [first], []).map((entry) => entry.item), [second]);
  assert.deepEqual(reconcilePendingQueue(pending, [], []).map((entry) => entry.item), [first, second]);

  // Poll arrives with server qm-... id before ack replaces client id -> renders 1 item, zero Saving… duplicate
  const serverQueued = [makeItem({ id: "qm-9", content: { text: "Queued once" } })];
  const optimistic = reconcilePendingQueue(
    [{ item: makeItem({ id: "project-send-9", content: { text: "Queued once" } }), confirmed: false, baselineSeq: 5, baselineQueueIds: [] }],
    serverQueued,
    [],
  ).map((entry) => entry.item);
  const markup = render({ items: [...serverQueued, ...optimistic], pendingIds: new Set(optimistic.map((i) => i.id)) });
  assert.match(markup, /Queued · 1/);
  assert.equal((markup.match(/Queued once/g) || []).length, 2); // title attr + span text of 1 item
  assert.doesNotMatch(markup, /Saving…/);

  // Drained into records before observed in queuedMessages -> tray renders empty
  const drainedOptimistic = reconcilePendingQueue(
    [{ item: makeItem({ id: "project-send-10", content: { text: "Flushed" } }), confirmed: false, baselineSeq: 5, baselineQueueIds: [] }],
    [],
    [{ seq: 6, author: "owner", content: { text: "Flushed" } }],
  ).map((entry) => entry.item);
  assert.equal(render({ items: drainedOptimistic }), "");
});

test("renders queued items with index, preview text, attachment/reply badges, and action buttons", () => {
  const markup = render({
    items: [
      makeItem({
        id: "msg-1",
        content: {
          text: "Check the state machine\ninvariants",
          reply_to: 12,
          attachments: [{ file: "a.png", name: "a.png", mime: "image/png", size: 123, sha256: "abc" }],
        },
      }),
      makeItem({
        id: "msg-2",
        position: 2,
        content: {
          text: "",
          attachments: [
            { file: "b.txt", name: "b.txt", mime: "text/plain", size: 10, sha256: "def" },
            { file: "c.txt", name: "c.txt", mime: "text/plain", size: 20, sha256: "ghi" },
          ],
        },
      }),
    ],
  });

  assert.match(markup, /class="composer-queue-tray"/);
  assert.match(markup, /Queued · 2/);
  assert.match(markup, /Check the state machine invariants/);
  assert.match(markup, /1 file/);
  assert.match(markup, /Reply/);
  assert.match(markup, /2 attachments/);
  assert.match(markup, /2 files/);
  assert.match(markup, /aria-label="Send now"/);
  assert.match(markup, /aria-label="Edit queued message"/);
  assert.match(markup, /aria-label="Remove queued message"/);
  assert.doesNotMatch(markup, /composer-queue-paused/);
  assert.doesNotMatch(markup, /composer-queue-resume/);
});

test("renders paused status and Resume action when any queued item is paused", () => {
  const pausedMarkup = render({
    scope: "task",
    scopeId: "task-9",
    items: [makeItem({ id: "msg-9", scopeType: "task", scopeId: "task-9", paused: true })],
  });

  assert.match(pausedMarkup, /class="composer-queue-tray is-paused"/);
  assert.match(pausedMarkup, /data-queue-scope="task"/);
  assert.match(pausedMarkup, /data-queue-scope-id="task-9"/);
  assert.match(pausedMarkup, /<span class="composer-queue-paused">Paused<\/span>/);
  assert.match(pausedMarkup, /<button type="button" class="composer-queue-resume">Resume<\/button>/);

  const withoutResume = render({
    items: [makeItem({ paused: true })],
    onResume: undefined,
  });
  assert.match(withoutResume, /composer-queue-paused/);
  assert.doesNotMatch(withoutResume, /composer-queue-resume/);
});

test("renders quiet Cmd+Enter hint only when onSendAllNow is available and not replaced by Resume", () => {
  const withSteer = render({
    items: [makeItem({ id: "msg-1" })],
    onSendAllNow: noop,
  });
  assert.match(withSteer, /<span class="composer-queue-hint">⌘↵ send now<\/span>/);
  assert.match(withSteer, /title="Send now \(⌘↵\)"/);

  const withoutSteer = render({
    items: [makeItem({ id: "msg-1" })],
  });
  assert.doesNotMatch(withoutSteer, /composer-queue-hint/);

  const pausedWithResume = render({
    items: [makeItem({ id: "msg-1", paused: true })],
    onSendAllNow: noop,
    onResume: noop,
  });
  assert.match(pausedWithResume, /composer-queue-resume/);
  assert.doesNotMatch(pausedWithResume, /composer-queue-hint/);
});

test("steerQueuedMessages flushes queued items sequentially in FIFO order", async () => {
  const seen = [];
  const items = [
    makeItem({ id: "msg-1", position: 1 }),
    makeItem({ id: "msg-2", position: 2 }),
    makeItem({ id: "msg-3", position: 3 }),
  ];

  await steerQueuedMessages(items, async (item) => {
    seen.push(`start:${item.id}`);
    await new Promise((resolve) => setTimeout(resolve, 1));
    seen.push(`end:${item.id}`);
  });

  assert.deepEqual(seen, [
    "start:msg-1",
    "end:msg-1",
    "start:msg-2",
    "end:msg-2",
    "start:msg-3",
    "end:msg-3",
  ]);
});

test("steerQueuedMessages is a no-op on an empty queue and stops on error", async () => {
  const called = [];
  await steerQueuedMessages([], (item) => called.push(item.id));
  assert.deepEqual(called, []);

  await assert.rejects(
    () => steerQueuedMessages(
      [makeItem({ id: "msg-1" }), makeItem({ id: "msg-2" })],
      async (item) => {
        called.push(item.id);
        if (item.id === "msg-1") throw new Error("boom");
      },
    ),
    /boom/,
  );
  assert.deepEqual(called, ["msg-1"]);
});
