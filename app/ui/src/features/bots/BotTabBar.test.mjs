import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let BotTabBar;
let BotDirectPage;
let ContextMenuProvider;
let ConfirmProvider;

before(async () => {
  if (!globalThis.location) globalThis.location = { protocol: "tauri:", hostname: "localhost" };
  if (!globalThis.document) {
    globalThis.document = {
      documentElement: {
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
      },
    };
  }
  globalThis.window = {
    __TAURI_INTERNALS__: { invoke: async () => ({ ok: true }) },
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
    addEventListener() {},
    removeEventListener() {},
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  };
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ BotTabBar } = await server.ssrLoadModule("/src/features/bots/BotTabBar.tsx"));
  ({ BotDirectPage } = await server.ssrLoadModule("/src/features/bots/BotDirectPage.tsx"));
  ({ ContextMenuProvider } = await server.ssrLoadModule("/src/components/ContextMenu.tsx"));
  ({ ConfirmProvider } = await server.ssrLoadModule("/src/components/WorkspaceDialog.tsx"));
});

after(async () => {
  await server?.close();
});

const wrap = (node) => React.createElement(
  ConfirmProvider,
  null,
  React.createElement(ContextMenuProvider, null, node),
);

const makeBot = (threads) => ({
  id: "bot-1",
  name: "Ada",
  command: ["claude", "--model", "sonnet"],
  directProjectId: "p-main",
  home: "",
  purpose: "",
  openAskCount: 0,
  unread: 0,
  attention: "",
  status: "idle",
  activeCount: 0,
  threads,
});

const mainThread = {
  id: "p-main",
  title: "Main",
  kind: "main",
  live: false,
  status: "idle",
  activity: "",
  unread: 0,
  attention: "",
  openAskCount: 0,
};

const sideThreadA = {
  id: "p-side-1",
  title: "Refactor review",
  kind: "side",
  live: true,
  status: "working",
  activity: "Running checks",
  unread: 0,
  attention: "",
  openAskCount: 0,
  recordCount: 3,
};

const sideThreadB = {
  id: "p-side-2",
  title: "Follow-up",
  kind: "side",
  live: true,
  status: "idle",
  activity: "",
  unread: 2,
  attention: "",
  openAskCount: 1,
  recordCount: 1,
};

test("BotTabBar stays silent at rest when no Side sessions exist", () => {
  for (const threads of [undefined, [mainThread]]) {
    const html = renderToStaticMarkup(wrap(React.createElement(BotTabBar, {
      bot: makeBot(threads),
      activeThreadId: "p-main",
      activeRecordCount: 0,
      onSelect() {},
      onNewSession() {},
    })));
    assert.match(html, /class="bot-tab-bar"/);
    assert.doesNotMatch(html, /has-tabs/);
    assert.doesNotMatch(html, /role="tablist"/);
    assert.doesNotMatch(html, /bot-tab-item/);
    assert.doesNotMatch(html, />Main</);
    assert.match(html, /class="bot-tab-add"[^>]*aria-label="New session"/);
    assert.match(html, /aria-haspopup="menu"/);
  }
});

test("BotTabBar renders inline Main and Side tabs when Side sessions exist", () => {
  const html = renderToStaticMarkup(wrap(React.createElement(BotTabBar, {
    bot: makeBot([mainThread, sideThreadA, sideThreadB]),
    activeThreadId: "p-side-1",
    activeRecordCount: 3,
    onSelect() {},
    onNewSession() {},
  })));
  assert.match(html, /class="bot-tab-bar has-tabs"/);
  assert.match(html, /role="tablist" aria-label="Bot sessions"/);
  assert.match(html, /data-thread-id="p-main" data-thread-kind="main"/);
  assert.match(html, /aria-selected="false" tabindex="-1" data-thread-id="p-main"/);
  assert.match(html, /aria-selected="true" tabindex="0" data-thread-id="p-side-1"/);
  assert.match(html, /class="live-dot is-working"/);
  assert.match(html, /class="bot-tab-badge is-warn"[^>]*>1</);
  assert.doesNotMatch(html, /aria-label="Close Main"/);
  assert.match(html, /aria-label="Close Refactor review"/);
  assert.match(html, /aria-label="Close Follow-up"/);
  assert.match(html, /class="bot-tab-add"[^>]*aria-label="New session"/);
});

test("BotTabBar shows unread badge when there are unread messages without open asks", () => {
  const html = renderToStaticMarkup(wrap(React.createElement(BotTabBar, {
    bot: makeBot([mainThread, { ...sideThreadB, openAskCount: 0, unread: 4 }]),
    activeThreadId: "p-main",
    activeRecordCount: 0,
    onSelect() {},
    onNewSession() {},
  })));
  assert.match(html, /class="bot-tab-badge" title="4 unread">4</);
  assert.doesNotMatch(html, /is-warn/);
});

test("BotTabBar shows spinner in `+` button when busy", () => {
  const html = renderToStaticMarkup(wrap(React.createElement(BotTabBar, {
    bot: makeBot([mainThread]),
    activeThreadId: "p-main",
    activeRecordCount: 0,
    busy: true,
    onSelect() {},
    onNewSession() {},
  })));
  assert.match(html, /class="bot-tab-add"[^>]*disabled=""/);
  assert.match(html, /spin-icon/);
});

test("BotDirectPage fuses BotTabBar inside the single .f6-head header", () => {
  const src = readFileSync(new URL("./BotDirectPage.tsx", import.meta.url), "utf8");
  const headerMatch = src.match(/<header className="f6-head" data-tauri-drag-region="deep">([\s\S]*?)<\/header>\s*<div className="bot-thread-host"/);
  assert.ok(headerMatch, "expected BotDirectPage .f6-head directly followed by .bot-thread-host");
  assert.match(headerMatch[1], /<div className="f6-head-left">[\s\S]*<BotTabBar[\s\S]*<\/div>\s*<div className="head-actions">/);
  assert.doesNotMatch(src.slice(headerMatch.index + headerMatch[0].length), /<BotTabBar/);
  assert.equal((src.match(/<BotTabBar/g) ?? []).length, 1);
  assert.ok(BotDirectPage);
});

test("BotTabBar submenu items and bot-tabs.css progressive disclosure contract", () => {
  const tsx = readFileSync(new URL("./BotTabBar.tsx", import.meta.url), "utf8");
  assert.match(tsx, /data-action="new-side-session"/);
  assert.match(tsx, /New side session/);
  assert.match(tsx, /"new-main-session"/);
  assert.match(tsx, /"new-tab-session"/);
  assert.match(tsx, /New main session/);
  assert.match(tsx, /Reset this session/);

  const css = readFileSync(new URL("../../styles/bot-tabs.css", import.meta.url), "utf8");
  assert.doesNotMatch(css, /min-height:\s*38px/);
  assert.doesNotMatch(css, /border-bottom:\s*1px solid/);
  assert.match(css, /\.bot-tab-bar:not\(\.has-tabs\)\s+\.bot-tab-add\s*\{\s*opacity:\s*0;/);
  assert.match(css, /\.f6-head:hover\s+\.bot-tab-add/);
  assert.match(css, /\.f6-head:focus-within\s+\.bot-tab-add/);
  assert.match(css, /\.bot-tab-bar\.has-tabs\s+\.bot-tab-add/);
  assert.match(css, /@media\s*\(hover:\s*none\),\s*\(pointer:\s*coarse\)/);
  assert.match(css, /-webkit-app-region:\s*no-drag/);
});
