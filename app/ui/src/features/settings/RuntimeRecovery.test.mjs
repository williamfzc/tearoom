// Browser contract for lazy runtime inspection and cleanup actions.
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
  server = await createServer({ configFile: false, esbuild: { jsx: "automatic" },
    root: fileURLToPath(new URL("../../..", import.meta.url)), logLevel: "error", server: { host: "127.0.0.1", port: 0 },
    plugins: [{ name: "runtime-test", configureServer(vite) {
      vite.middlewares.use("/__runtime-test", (_req, res) => {
        res.setHeader("Content-Type", "text/html");
        res.end('<div id="root"></div><script type="module" src="/src/features/settings/__runtime-test-entry.js"></script>');
      });
    }, resolveId(id) { if (id.endsWith("/__runtime-test-entry.js")) return "\0runtime-test-entry"; },
    load(id) { if (id === "\0runtime-test-entry") return `
      import React from 'react'; import { createRoot } from 'react-dom/client';
      import { RuntimeRecovery } from '/src/features/settings/RuntimeRecovery.tsx';
      window.calls = []; window.__TAURI_INTERNALS__ = { invoke: async (cmd, args) => {
        window.calls.push([cmd, args]);
        if (cmd === 'runtime_cleanup_finished') return {removed:2,errors:[]};
        if (cmd === 'runtime_status') return {running:true,hc:{reachable:true,status:{version:'1.2',uptime_ms:120000,live:3,finished:2},sessions:[
          {address:'service',name:'tearoom-service',kind:'service',detail:'Service'},
          {address:'orphan',name:'tr-w-old',kind:'orphan',detail:'Completed'},
          {address:'external',name:'zsh',kind:'external',detail:''}]}};
      }};
      createRoot(document.getElementById('root')).render(React.createElement(RuntimeRecovery));`; } }],
  });
  await server.listen();
  browser = await chromium.launch({ ...browserOptions(chromium), headless: true });
  page = await browser.newPage({ viewport: { width: 320, height: 720 } });
  await page.goto(`http://127.0.0.1:${server.config.server.port}/__runtime-test`);
});
after(async () => { await browser?.close(); await server?.close(); });

test("inspection loads on demand and only offers cleanup for orphan workers", { skip: !chromium && "Playwright is not installed" }, async () => {
  assert.equal(await page.evaluate(() => window.calls.length), 0);
  await page.getByText('Inspect runtime status').click();
  await page.getByText('Orphan worker', { exact: true }).waitFor();
  assert.match(await page.locator('.runtime-load').innerText(), /1\.2.*2 min.*3 live · 2 finished/s);
  assert.equal(await page.getByRole('button', { name: /Kill orphan worker/ }).count(), 1);
  assert.equal(await page.getByText('zsh', { exact: true }).count(), 0);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await page.getByRole('button', { name: 'Kill orphan worker tr-w-old' }).click();
  await page.getByText('Orphan worker terminated.').waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls.find(([cmd]) => cmd === 'runtime_cleanup_orphan')), ['runtime_cleanup_orphan', {address:'orphan'}]);
  await page.getByRole('button', { name: 'Clear finished' }).click();
  await page.getByText('Cleared 2 finished records in this workspace.').waitFor();
  assert.ok(await page.evaluate(() => window.calls.some(([cmd]) => cmd === 'runtime_cleanup_finished')));
  const before = await page.evaluate(() => window.calls.length);
  await page.getByRole('button', { name: 'Refresh' }).click();
  await page.waitForFunction((count) => window.calls.length > count, before);
});
