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
let followUpForKey;
let modifierHint;
let shortcutHint;
let sendModePreference;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
  });
  ({ followUpForKey, modifierHint, shortcutHint, sendModePreference } = await server.ssrLoadModule("/src/state/sendMode.ts"));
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
