/**
 * Unit tests for Composer working-state Stop button slot behavior.
 *   node --test src/components/Composer.test.mjs
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let Composer;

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
  });
  ({ Composer } = await server.ssrLoadModule("/src/components/Composer.tsx"));
  // Remove the minimal document stub so TipTap's useEditor skips DOM creation during SSR.
  delete globalThis.document;
});

after(() => server.close());

const renderComposer = (overrides = {}) =>
  renderToStaticMarkup(
    React.createElement(Composer, {
      scope: "project",
      id: "proj-1",
      storageKey: "ws:proj-1",
      name: "project-composer",
      formClass: "composer-form",
      rowClass: "composer-row",
      ariaLabel: "Message",
      submitLabel: "Send",
      placeholder: "Write a message",
      candidates: [],
      recipients: () => undefined,
      send: async () => {},
      ...overrides,
    }),
  );

test("empty working composer renders bottom-right Stop icon button and no inline Stop", () => {
  const html = renderComposer({
    storageKey: "ws:proj-empty-working",
    stopAction: { onStop: () => {}, pending: false },
  });
  assert.match(html, /class="secondary composer-stop composer-send"/);
  assert.match(html, /type="button"/);
  assert.match(html, /aria-label="Stop"/);
  assert.match(html, /title="Stop"/);
  assert.doesNotMatch(html, /composer-stop-inline/);
  assert.doesNotMatch(html, /role="status">Stopping…<\/span>/);
});

test("empty working composer in pending stop state renders Stopping status and disables Stop button", () => {
  const html = renderComposer({
    storageKey: "ws:proj-pending-stop",
    stopAction: { onStop: () => {}, pending: true },
  });
  assert.match(html, /role="status">Stopping…<\/span>/);
  assert.match(html, /class="secondary composer-stop composer-send"/);
  assert.match(html, /aria-label="Stopping…"/);
  assert.match(html, /disabled=""/);
  assert.doesNotMatch(html, /composer-stop-inline/);
});

test("idle composer renders bottom-right Send button and no inline Stop", () => {
  const html = renderComposer({
    storageKey: "ws:proj-idle",
    stopAction: undefined,
  });
  assert.match(html, /class="primary composer-send"/);
  assert.match(html, /type="submit"/);
  assert.match(html, /aria-label="Send"/);
  assert.doesNotMatch(html, /composer-stop-inline/);
  assert.doesNotMatch(html, /composer-stop\b/);
});

test("Composer never renders composer-stop-inline when stopInSlot is false", () => {
  const src = readFileSync(fileURLToPath(new URL("./Composer.tsx", import.meta.url)), "utf8");
  assert.doesNotMatch(src, /composer-stop-inline/);
  assert.match(src, /const stopInSlot = Boolean\(props\.stopAction && !draft\.text\.trim\(\) && attachments\.total === 0 && !busy\);/);
  assert.match(src, /\{stopInSlot && props\.stopAction\?\.pending && <span role="status">Stopping…<\/span>\}/);
});
