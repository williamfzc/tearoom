// Browser contract for Worker priority controls and failed-save recovery.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { globSync } from "node:fs";
import { homedir } from "node:os";
import { createServer } from "vite";
import { browserOptions } from "../../../../../scripts/browser-support.mjs";

let server, browser, page, chromium;
for (const candidate of ["playwright", ...globSync(`${homedir()}/.npm/_npx/*/node_modules/playwright/index.mjs`)]) {
  try { chromium = (await import(candidate)).chromium; break; } catch { /* Optional browser test. */ }
}
before(async () => {
  if (!chromium) return;
  server = await createServer({
    configFile: false, esbuild: { jsx: "automatic" },
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    logLevel: "error", server: { host: "127.0.0.1", port: 0 },
    plugins: [{ name: "worker-settings-test", configureServer(vite) {
      vite.middlewares.use("/__worker-test", (_req, res) => {
        res.setHeader("Content-Type", "text/html");
        res.end('<div id="root"></div><script type="module" src="/src/features/settings/__worker-test-entry.js"></script>');
      });
    }, resolveId(id) { if (id.endsWith("/__worker-test-entry.js")) return "\0worker-test-entry"; },
    load(id) { if (id === "\0worker-test-entry") return `
      import React from 'react'; import { createRoot } from 'react-dom/client';
      import { WorkspaceSettings } from '/src/features/settings/WorkspaceSettings.tsx';
      const policy = { defaultAgent: 'a', priority: ['a','disabled','b','c'], agents: {
        a: {allowed:true,model:null}, disabled: {allowed:false,model:null}, b: {allowed:true,model:null}, c: {allowed:true,model:null}
      }, allowCustomCommand:false };
      window.saves = []; window.failSave = false;
      createRoot(document.getElementById('root')).render(React.createElement(WorkspaceSettings, {
        path:'/test', policy, onSave: async (next) => { window.saves.push(next); if (window.failSave) throw Error('Save failed'); return {policy:next}; }
      }));`; } }],
  });
  await server.listen();
  browser = await chromium.launch({ ...browserOptions(chromium), headless: true });
  page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.config.server.port}/__worker-test`);
  await page.locator('[data-agent-id="a"]').waitFor();
});
after(async () => { await browser?.close(); await server?.close(); });
const order = () => page.locator('.settings-worker-row').evaluateAll((rows) => rows.map((row) => row.dataset.agentId));

test("keyboard and pointer reorder save once, preserve disabled position and roll back failures", { skip: !chromium && "Playwright is not installed" }, async () => {
  await page.getByRole('button', { name: 'Move b up' }).focus();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => window.saves.length === 1);
  assert.deepEqual(await order(), ['b', 'a', 'c']);
  assert.deepEqual(await page.evaluate(() => window.saves[0].priority), ['b', 'disabled', 'a', 'c']);
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Move b down');
  const handle = page.locator('[data-agent-id="c"] .worker-drag');
  const target = page.locator('[data-agent-id="b"]');
  const from = await handle.boundingBox(); const to = await target.boundingBox();
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down(); await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2); await page.mouse.up();
  await page.waitForFunction(() => window.saves.length === 2);
  assert.deepEqual(await order(), ['c', 'b', 'a']);
  await page.evaluate(() => { window.failSave = true; });
  await page.getByRole('button', { name: 'Move c down' }).click();
  await page.getByRole('status').filter({ hasText: 'Save failed' }).waitFor();
  assert.deepEqual(await order(), ['c', 'b', 'a']);
  assert.equal(await page.evaluate(() => window.saves.length), 3);
});
