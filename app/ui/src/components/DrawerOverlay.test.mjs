/**
 * Regression tests for right-hand drawer topbar layout and I-UI-4 overlay dismissal.
 *   node --test src/components/DrawerOverlay.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let resolveOutsidePointerDismiss;
let DRAWER_KEEP_SELECTOR;
let FilePreviewDrawer;
let TerminalDrawer;
let TERMINAL_DRAWER_MODE_KEY;
let readTerminalDrawerMode;
let saveTerminalDrawerMode;
let pasteTerminalClipboard;
let TerminalTouchBar;
let TOUCH_TERMINAL_KEYS;
let ActiveWorkers;
let ProjectWakes;
let BotSchedulesModal;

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
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
    ssr: { noExternal: ["@xterm/xterm", "@xterm/addon-fit"] },
  });
  ({ resolveOutsidePointerDismiss, DRAWER_KEEP_SELECTOR } = await server.ssrLoadModule("/src/Shell.tsx"));
  ({ FilePreviewDrawer } = await server.ssrLoadModule("/src/components/MediaPreview.tsx"));
  ({ TerminalDrawer, TERMINAL_DRAWER_MODE_KEY, readTerminalDrawerMode, saveTerminalDrawerMode, pasteTerminalClipboard } = await server.ssrLoadModule("/src/components/TerminalDrawer.tsx"));
  ({ TerminalTouchBar, TOUCH_TERMINAL_KEYS } = await server.ssrLoadModule("/src/components/TerminalTouchBar.tsx"));
  ({ ActiveWorkers } = await server.ssrLoadModule("/src/features/tasks/ActiveWorkers.tsx"));
  ({ ProjectWakes } = await server.ssrLoadModule("/src/features/projects/ProjectWakes.tsx"));
  ({ BotSchedulesModal } = await server.ssrLoadModule("/src/features/bots/BotSchedulesModal.tsx"));
});

after(() => server.close());

const noop = () => {};
const noopAsync = async () => true;

test("I-UI-4: outside pointerdown never dismisses drawer or Task Side Peek while a floating menu is open", () => {
  const result = resolveOutsidePointerDismiss({
    button: 0,
    modalOpen: false,
    popoverOpen: true,
    previewOpen: false,
    previewFull: false,
    drawerOpen: true,
    taskOpen: true,
    matchesTarget: () => false,
  });
  assert.equal(result, "none");
});

test("I-UI-4: clicking a [data-drawer-trigger] button does not pre-close an open drawer", () => {
  const result = resolveOutsidePointerDismiss({
    button: 0,
    modalOpen: false,
    popoverOpen: false,
    previewOpen: false,
    previewFull: false,
    drawerOpen: true,
    taskOpen: true,
    matchesTarget: (selector) => selector === DRAWER_KEEP_SELECTOR,
  });
  assert.equal(result, "none");
});

test("I-UI-4: outside pointerdown dismisses strictly one layer at a time (preview -> drawer -> task)", () => {
  const base = {
    button: 0,
    modalOpen: false,
    popoverOpen: false,
    previewFull: false,
    matchesTarget: () => false,
  };
  assert.equal(resolveOutsidePointerDismiss({ ...base, previewOpen: true, drawerOpen: true, taskOpen: true }), "preview");
  assert.equal(resolveOutsidePointerDismiss({ ...base, previewOpen: false, drawerOpen: true, taskOpen: true }), "drawer");
  assert.equal(resolveOutsidePointerDismiss({ ...base, previewOpen: false, drawerOpen: false, taskOpen: true }), "task");
});

test("FilePreviewDrawer places Close and Expand on the left, title in the middle, and Open folder on the right", () => {
  const markup = renderToStaticMarkup(
    React.createElement(FilePreviewDrawer, {
      target: { scope: "task", id: "task-1", file: "report.md" },
      full: false,
      onToggleFull: noop,
      onClose: noop,
    }),
  );
  const closeIdx = markup.indexOf('aria-label="Close preview"');
  const expandIdx = markup.indexOf('aria-label="Full screen"');
  const nameIdx = markup.indexOf('class="drawer-name mono"');
  const folderIdx = markup.indexOf(">Open folder<");
  assert.ok(
    closeIdx > -1 && expandIdx > closeIdx && nameIdx > expandIdx && folderIdx > nameIdx,
    "expected Close -> Expand -> Title -> Open folder ordering",
  );
});

test("TerminalDrawer places Close and Expand on the left, title in the middle, and status on the right", () => {
  const markup = renderToStaticMarkup(React.createElement(TerminalDrawer, {}));
  const closeIdx = markup.indexOf('id="drawer-close"');
  const expandIdx = markup.indexOf('id="drawer-fullscreen"');
  const titleIdx = markup.indexOf('id="drawer-title"');
  const statusIdx = markup.indexOf('id="drawer-status"');
  assert.ok(
    closeIdx > -1 && expandIdx > closeIdx && titleIdx > expandIdx && statusIdx > titleIdx,
    "expected #drawer-close -> #drawer-fullscreen -> #drawer-title -> #drawer-status ordering",
  );
});

test("TerminalDrawer persists split/full mode preference in localStorage and falls back to split", () => {
  const previous = globalThis.window.localStorage;
  const store = new Map();
  globalThis.window.localStorage = {
    getItem: (key) => store.get(key) ?? null,
    setItem: (key, value) => { store.set(key, String(value)); },
    removeItem: (key) => { store.delete(key); },
  };
  try {
    assert.equal(readTerminalDrawerMode(), "split");
    saveTerminalDrawerMode("full");
    assert.equal(store.get(TERMINAL_DRAWER_MODE_KEY), "full");
    assert.equal(readTerminalDrawerMode(), "full");
    const fullMarkup = renderToStaticMarkup(React.createElement(TerminalDrawer, {}));
    assert.match(fullMarkup, /class="drawer fullscreen"/);
    assert.match(fullMarkup, /aria-label="Exit full screen"/);

    saveTerminalDrawerMode("split");
    assert.equal(store.get(TERMINAL_DRAWER_MODE_KEY), "split");
    assert.equal(readTerminalDrawerMode(), "split");
    const splitMarkup = renderToStaticMarkup(React.createElement(TerminalDrawer, {}));
    assert.match(splitMarkup, /class="drawer"/);
    assert.match(splitMarkup, /aria-label="Full screen"/);

    store.set(TERMINAL_DRAWER_MODE_KEY, "invalid");
    assert.equal(readTerminalDrawerMode(), "split");

    globalThis.window.localStorage = {
      getItem: () => { throw new Error("blocked"); },
      setItem: () => { throw new Error("blocked"); },
      removeItem: () => { throw new Error("blocked"); },
    };
    assert.equal(readTerminalDrawerMode(), "split");
    assert.doesNotThrow(() => saveTerminalDrawerMode("full"));
  } finally {
    globalThis.window.localStorage = previous;
  }
});

test("ActiveWorkers blocked Open terminal button carries data-drawer-trigger", () => {
  const markup = renderToStaticMarkup(
    React.createElement(ActiveWorkers, {
      task: {
        id: "task-10",
        projectId: "proj-1",
        number: 10,
        title: "Fix drawer",
        status: "in_progress",
        assignees: [],
        tags: [],
        needsYou: [{ reason: "blocked", worker: "w-1", state: "blocked" }],
        openAsks: [],
        updated: "2026-12-12T00:00:00Z",
      },
      workers: [{ id: "w-1", state: "running", panelStatus: "blocked", command: ["pi"] }],
      onTerminal: noop,
      mutate: noopAsync,
    }),
  );
  assert.match(markup, /data-drawer-trigger="true"[^>]*>Open terminal<\/button>/);
});

test("Direct Manipulation: running ProjectWakes row and BotSchedulesModal status trigger drawer directly without terminal-trigger", () => {
  const wakesHtml = renderToStaticMarkup(
    React.createElement(ProjectWakes, {
      project: "proj-1",
      bots: [{ id: "bot-1", name: "pi" }],
      wakes: [{ seq: 5, text: "Nightly check", schedule: { every: 3600 }, running: { name: "w-5", occurrence: 3 } }],
      onWakeTerminal: noop,
    }),
  );
  assert.match(wakesHtml, /<button type="button" data-drawer-trigger="true" class="task-row-main wake-row-trigger"[^>]*aria-label="Open Wake e5 terminal"[\s\S]*?live-dot is-working[\s\S]*?class="direct-cue"/);
  assert.doesNotMatch(wakesHtml, /terminal-trigger/);
  assert.match(wakesHtml, />Pause<\/button><button type="button" class="secondary">Run now<\/button><button type="button" class="secondary">Cancel<\/button>/);

  const schedulesHtml = renderToStaticMarkup(
    React.createElement(BotSchedulesModal, {
      bot: { id: "bot-1", name: "pi", directProjectId: "p-direct" },
      wakes: [{ seq: 8, text: "Morning digest", schedule: { cron: "0 9 * * *" }, running: { name: "w-8", occurrence: 1 } }],
      agents: [],
      onCancel: noop,
      onWakeTerminal: noop,
      onChanged: noopAsync,
    }),
  );
  assert.match(schedulesHtml, /<button type="button" data-drawer-trigger="true" class="schedule-status is-clickable"[^>]*aria-label="Open Wake e8 terminal"[\s\S]*?live-dot is-working[\s\S]*?Running[\s\S]*?class="direct-cue"/);
  assert.doesNotMatch(schedulesHtml, /terminal-trigger/);
  assert.match(schedulesHtml, />Pause<\/button><button type="button" class="secondary">Run now<\/button><button type="button" class="secondary">Cancel<\/button>/);
});

test("Mobile touch terminal bar exposes Esc, Tab, Ctrl+C, arrows, Enter, and Paste", () => {
  const byId = Object.fromEntries(TOUCH_TERMINAL_KEYS.map((k) => [k.id, k.data]));
  assert.equal(byId.esc, "\x1b");
  assert.equal(byId.tab, "\t");
  assert.equal(byId["ctrl-c"], "\x03");
  assert.equal(byId.up, "\x1b[A");
  assert.equal(byId.down, "\x1b[B");
  assert.equal(byId.left, "\x1b[D");
  assert.equal(byId.right, "\x1b[C");
  assert.equal(byId.enter, "\r");
  const markup = renderToStaticMarkup(
    React.createElement(TerminalTouchBar, { disabled: false, onSend: noop, onPaste: noop }),
  );
  assert.match(markup, /id="drawer-touch-keys"/);
  assert.match(markup, /aria-label="Send Ctrl\+C"[^>]*>Ctrl\+C<\/button>/);
  assert.match(markup, /aria-label="Paste from clipboard"[^>]*>Paste<\/button>/);
});

test("I-UI-4: sidebar collapse and expand toggles do not dismiss open overlays", () => {
  for (const state of [
    { previewOpen: true, drawerOpen: false, taskOpen: true },
    { previewOpen: false, drawerOpen: true, taskOpen: true },
    { previewOpen: false, drawerOpen: false, taskOpen: true },
  ]) {
    for (const cls of [".rail-head-btn", ".rail-expand-btn"]) {
      const result = resolveOutsidePointerDismiss({
        button: 0,
        modalOpen: false,
        popoverOpen: false,
        previewFull: false,
        ...state,
        matchesTarget: (selector) => selector.includes(cls),
      });
      assert.equal(result, "none");
    }
  }
});

test("clipboard permission cannot redirect input into a replacement terminal", async () => {
  const writes = [];
  const first = { write: (text) => writes.push(["first", text]) };
  const second = { write: (text) => writes.push(["second", text]) };
  let current = first;
  let finish;
  const paste = pasteTerminalClipboard(() => current, () => new Promise((resolve) => { finish = resolve; }));
  current = second;
  finish("private text");
  await paste;
  assert.deepEqual(writes, []);
  await pasteTerminalClipboard(() => current, async () => "current text");
  assert.deepEqual(writes, [["second", "current text"]]);
});
