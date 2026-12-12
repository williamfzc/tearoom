/**
 * Unit tests for the working-Bot send shortcut preference.
 *
 * app/ui has no test runner, so this uses Node's built-in test runner plus
 * Vite's SSR module loader (both already installed) and needs no config:
 *   node --test src/state/sendMode.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let beginComposerSubmit;
let sameMentionNames;
let followUpForKey;
let isComposerSubmitKey;
let isQueueSteerKey;
let modifierHint;
let shortcutHint;
let sendModePreference;
let syncComposerComposing;
let syncSuggestionOpen;
let resolveComposerEnter;
let reconcilePendingMessages;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  ({
    beginComposerSubmit,
    sameMentionNames,
    followUpForKey,
    isComposerSubmitKey,
    isQueueSteerKey,
    modifierHint,
    shortcutHint,
    sendModePreference,
    syncComposerComposing,
    syncSuggestionOpen,
    resolveComposerEnter,
    reconcilePendingMessages,
  } = await server.ssrLoadModule("/src/state/sendMode.ts"));
});

after(() => server.close());

test("enter_queue: Enter queues and Cmd/Ctrl+Enter follows up", () => {
  assert.equal(followUpForKey("enter_queue", { metaKey: false, ctrlKey: false }), false);
  assert.equal(followUpForKey("enter_queue", { metaKey: true, ctrlKey: false }), true);
  assert.equal(followUpForKey("enter_queue", { metaKey: false, ctrlKey: true }), true);
});

test("enter_followup: Enter follows up and Cmd/Ctrl+Enter queues", () => {
  assert.equal(followUpForKey("enter_followup", { metaKey: false, ctrlKey: false }), true);
  assert.equal(followUpForKey("enter_followup", { metaKey: true, ctrlKey: false }), false);
  assert.equal(followUpForKey("enter_followup", { metaKey: false, ctrlKey: true }), false);
});

test("the default preference is enter_queue", () => {
  assert.equal(sendModePreference(), "enter_queue");
});

test("hints name the opposite key for the current mode", () => {
  assert.equal(modifierHint("enter_queue"), "⌘/Ctrl+Enter follows up");
  assert.equal(modifierHint("enter_followup"), "⌘/Ctrl+Enter queues");
  assert.equal(shortcutHint("enter_queue"), "Enter queues · ⌘/Ctrl+Enter follows up");
  assert.equal(shortcutHint("enter_followup"), "Enter follows up · ⌘/Ctrl+Enter queues");
});

const key = (overrides = {}) => ({
  key: "Enter",
  metaKey: false,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  isComposing: false,
  keyCode: 13,
  ...overrides,
});

test("isComposerSubmitKey and isQueueSteerKey distinguish Cmd/Ctrl+Enter from plain, newline, IME, and mention Enter", () => {
  assert.equal(isComposerSubmitKey(key()), true);
  assert.equal(isQueueSteerKey(key()), false);

  assert.equal(isComposerSubmitKey(key({ metaKey: true })), true);
  assert.equal(isQueueSteerKey(key({ metaKey: true })), true);

  assert.equal(isComposerSubmitKey(key({ ctrlKey: true })), true);
  assert.equal(isQueueSteerKey(key({ ctrlKey: true })), true);

  assert.equal(isComposerSubmitKey(key({ shiftKey: true })), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true, shiftKey: true })), false);
  assert.equal(isComposerSubmitKey(key({ altKey: true })), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true, altKey: true })), false);

  // IME composing guards
  assert.equal(isComposerSubmitKey(key({ isComposing: true })), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true, isComposing: true })), false);
  assert.equal(isComposerSubmitKey(key({ keyCode: 229 })), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true, keyCode: 229 })), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true }), true, false), false);

  // @mention dropdown open guard
  assert.equal(isComposerSubmitKey(key(), false, true), false);
  assert.equal(isQueueSteerKey(key({ metaKey: true }), false, true), false);
});


test("mention names compare by content rather than Set identity or order", () => {
  assert.equal(sameMentionNames(new Set(["Ada", "Bo"]), new Set(["Bo", "Ada"])), true);
  assert.equal(sameMentionNames(new Set(["Ada"]), new Set(["Bo"])), false);
  assert.equal(sameMentionNames(new Set(), new Set(["Bo"])), false);
});

test("waiting uploads and a synchronous lock block repeated submissions", () => {
  const lock = { current: false };
  assert.equal(beginComposerSubmit(lock, 1), false);
  assert.equal(lock.current, false);
  assert.equal(beginComposerSubmit(lock, 0), true);
  assert.equal(beginComposerSubmit(lock, 0), false);
  lock.current = false;
  assert.equal(beginComposerSubmit(lock, 0), true);
});

test("syncComposerComposing self-heals stale composingRef while preserving active IME signals", () => {
  const composing = { current: true };
  // Stale ref with view.composing=false, isComposing=false, keyCode=13 heals immediately
  assert.equal(syncComposerComposing(composing, key(), false), false);
  assert.equal(composing.current, false);

  // Active ProseMirror view.composing keeps composition active
  composing.current = true;
  assert.equal(syncComposerComposing(composing, key(), true), true);
  assert.equal(composing.current, true);

  // Active browser event.isComposing or keyCode 229 keeps composition active
  assert.equal(syncComposerComposing(composing, key({ isComposing: true }), false), true);
  assert.equal(syncComposerComposing(composing, key({ keyCode: 229 }), false), true);
  assert.equal(composing.current, true);
});

test("syncSuggestionOpen self-heals stale mention ref when listbox is null, detached, or empty", () => {
  const open = { current: true };
  assert.equal(syncSuggestionOpen(open, { isConnected: true, childElementCount: 2 }), true);
  assert.equal(open.current, true);

  assert.equal(syncSuggestionOpen(open, { isConnected: false, childElementCount: 2 }), false);
  assert.equal(open.current, false);

  open.current = true;
  assert.equal(syncSuggestionOpen(open, { isConnected: true, childElementCount: 0 }), false);
  assert.equal(open.current, false);

  open.current = true;
  assert.equal(syncSuggestionOpen(open, null), false);
  assert.equal(open.current, false);
});

test("resolveComposerEnter self-heals stale refs, blocks busy Enter from leaking newlines, and respects IME/Shift+Enter", () => {
  const liveList = { isConnected: true, childElementCount: 1 };
  const detachedList = { isConnected: false, childElementCount: 1 };

  // Stale composingRef + stale suggestionOpenRef both self-heal and submit
  const composing = { current: true };
  const suggestionOpen = { current: true };
  assert.equal(resolveComposerEnter(key(), { composing, viewComposing: false, suggestionOpen, mentionList: detachedList }), "submit");
  assert.equal(composing.current, false);
  assert.equal(suggestionOpen.current, false);

  // Active IME candidate commit Enter passes through (does not send)
  assert.equal(resolveComposerEnter(key({ isComposing: true }), { composing: { current: true }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null }), "passthrough");
  assert.equal(resolveComposerEnter(key({ keyCode: 229 }), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null }), "passthrough");
  assert.equal(resolveComposerEnter(key(), { composing: { current: true }, viewComposing: true, suggestionOpen: { current: false }, mentionList: null }), "passthrough");

  // Live mention listbox passes through to mention selection
  assert.equal(resolveComposerEnter(key(), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: true }, mentionList: liveList }), "passthrough");

  // Busy/waiting/failure blocks Enter so preventDefault runs and TipTap never inserts a newline
  assert.equal(resolveComposerEnter(key(), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null, submitBlocked: true }), "block");

  // Post-compositionend grace window blocks Enter without sending or inserting a newline
  assert.equal(resolveComposerEnter(key(), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null, recentCompositionEnd: true }), "block");

  // Shift+Enter and Alt+Enter always pass through to insert a newline, even when busy
  assert.equal(resolveComposerEnter(key({ shiftKey: true }), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null, submitBlocked: true }), "passthrough");
  assert.equal(resolveComposerEnter(key({ altKey: true }), { composing: { current: false }, viewComposing: false, suggestionOpen: { current: false }, mentionList: null, submitBlocked: true }), "passthrough");
});

test("reconcilePendingMessages prevents duplicate flash across poll-before-ack, exact seq, back-to-back identical sends, and baseline boundaries", () => {
  const rec = (seq, author, text) => ({ seq, author, content: { text } });

  // 1. Poll-before-ack: settledSeq undefined + matching owner record with seq > baselineSeq -> zero duplicate
  assert.deepEqual(
    reconcilePendingMessages(
      [{ key: "k1", text: "你好", baselineSeq: 10 }],
      [rec(10, "owner", "old"), rec(11, "owner", "你好")],
    ),
    [],
  );

  // 2. Exact settledSeq match (even when text differs, e.g. attachment-only placeholder)
  assert.deepEqual(
    reconcilePendingMessages(
      [{ key: "k1", text: "Attachment", baselineSeq: 10, settledSeq: 11 }],
      [rec(11, "owner", "")],
    ),
    [],
  );

  // 3. Two identical back-to-back sends reconcile 1-to-1
  const twoPending = [
    { key: "k1", text: "ping", baselineSeq: 10 },
    { key: "k2", text: "ping", baselineSeq: 10 },
  ];
  assert.deepEqual(
    reconcilePendingMessages(twoPending, [rec(11, "owner", "ping")]).map((item) => item.key),
    ["k2"],
  );
  assert.deepEqual(
    reconcilePendingMessages(twoPending, [rec(11, "owner", "ping"), rec(12, "owner", "ping")]),
    [],
  );

  // 4. Older identical message (seq <= baselineSeq) does NOT hide new pending send
  assert.deepEqual(
    reconcilePendingMessages(
      [{ key: "k1", text: "ping", baselineSeq: 10 }],
      [rec(10, "owner", "ping")],
    ).map((item) => item.key),
    ["k1"],
  );

  // 5. Bot record with identical text does NOT hide owner pending send
  assert.deepEqual(
    reconcilePendingMessages(
      [{ key: "k1", text: "ping", baselineSeq: 10 }],
      [rec(11, "bot-1", "ping")],
    ).map((item) => item.key),
    ["k1"],
  );

  // 6. Settled item claims its exact seq before unsettled fallback runs
  assert.deepEqual(
    reconcilePendingMessages(
      [
        { key: "k1", text: "ping", baselineSeq: 10 },
        { key: "k2", text: "ping", baselineSeq: 10, settledSeq: 12 },
      ],
      [rec(12, "owner", "ping")],
    ).map((item) => item.key),
    ["k1"],
  );
});
