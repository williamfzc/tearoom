// Browser regressions for host selection, registry responses, and terminal lifecycle.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { globSync } from "node:fs";
import { homedir } from "node:os";
import { createServer } from "vite";
import { browserOptions } from "../../../../scripts/browser-support.mjs";

let chromium, browser, server, page, url;
for (const candidate of [process.env.PLAYWRIGHT, "playwright", ...globSync(`${homedir()}/.npm/_npx/*/node_modules/playwright/index.mjs`)].filter(Boolean)) {
  try { chromium = (await import(candidate)).chromium; break; } catch { /* Try the next installation. */ }
}

const fixture = `
import React, { useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { useWorkspace } from '/src/state/useWorkspace';
import { notifyHostRegistryChanged } from '/src/ipc/hosts';
import { TerminalDrawer } from '/src/components/TerminalDrawer';
import { BotSettingsModal } from '/src/features/bots/BotSettingsModal';
const remote = {workspaceId:'remote',label:'Remote',origin:'http://remote'};
const snapshot = (title) => ({initialized:true, home:'/test', serviceError:null, bots:[],
  projects:title ? [{id:'p',title,tasks:[]}] : [], workerPolicy:{}, workspaceTags:[]});
window.live = false;
window.registryChanged = notifyHostRegistryChanged;
window.__TAURI_INTERNALS__ = { invoke: async (command, args = {}) => {
  if (command === 'host_list') {
    if (window.deferRegistry) return new Promise((resolve) => (window.registryReplies ||= []).push(resolve));
    if (window.failRegistry) throw Error('registry unavailable');
    return [remote];
  }
  if (command === 'host_rpc') {
    if (args.command === 'workspace_snapshot') {
      if (!window.firstRemote) {
        window.firstRemote = true;
        return new Promise((resolve) => { window.finishOldRemote = () => resolve(snapshot('old')); });
      }
      return snapshot('new');
    }
    if (args.command === 'available_agents') return {agents:[]};
    if (args.command === 'project_detail') return {};
    if (args.command === 'project_records') return {records:[]};
    throw Error('Unexpected remote command ' + args.command);
  }
  if (command === 'workspace_snapshot') return snapshot('');
  if (command === 'available_agents') return {agents:[]};
  if (command === 'panel_info') return {live:window.live,status:'idle'};
  if (command === 'attach_panel') return {session:1};
  if (command === 'detach_panel' || command === 'terminal_resize') return {};
  if (command === 'bot_file_read') return new Promise((resolve) => { window.finishSoul = () => resolve({content:'Original role'}); });
  throw Error('Unexpected command ' + command);
}};
function Fixture() {
  const ws = useWorkspace();
  const drawer = useRef(null);
  return React.createElement(React.Fragment, null,
    React.createElement('button', {onClick:() => {ws.select({kind:'settings',id:null},null,'remote'); void ws.refresh();}}, 'Select remote'),
    React.createElement('button', {onClick:() => drawer.current.show({project:'p',bot:'b'},'Bot','local')}, 'Show terminal'),
    React.createElement('pre', {id:'state'}, JSON.stringify({host:ws.hostKey,hosts:ws.hosts.map(h => ({key:h.key,status:h.status,title:h.snapshot?.projects[0]?.title})),error:ws.readError})),
    React.createElement(TerminalDrawer, {ref:drawer}),
    React.createElement(BotSettingsModal, {bot:{id:'b',name:'Bot',command:['agent'],directProjectId:'p'},hostKey:'local',onCancel(){},onSaved(){},onDeleted(){}}));
}
createRoot(document.getElementById('root')).render(React.createElement(Fixture));
`;

before(async () => {
  if (!chromium) return;
  server = await createServer({
    configFile:false, esbuild:{jsx:"automatic"}, root:fileURLToPath(new URL("../..", import.meta.url)),
    logLevel:"error", server:{host:"127.0.0.1",port:0},
    plugins:[{name:"workspace-sync-fixture", configureServer(vite) {
      vite.middlewares.use("/__workspace-test", (_req,res) => {
        res.setHeader("Content-Type","text/html");
        res.end('<style>#drawer{width:600px;height:300px}.drawer-terminal{width:580px;height:220px}</style><div id="root"></div><script type="module" src="/__workspace-entry.js"></script>');
      });
    },resolveId(id){if(id === "/__workspace-entry.js") return "\0workspace-entry";},
    load(id){if(id === "\0workspace-entry") return fixture;}}],
  });
  await server.listen();
  url = `http://127.0.0.1:${server.config.server.port}/__workspace-test`;
  browser = await chromium.launch({...browserOptions(chromium),headless:true});
});
after(async () => { await browser?.close(); await server?.close(); });
async function open() {
  await page?.close();
  page = await browser.newPage();
  await page.goto(url);
  await page.waitForFunction(() => Boolean(window.finishOldRemote) && Boolean(window.finishSoul));
}
const state = () => page.locator("#state").textContent().then(JSON.parse);
const skip = !chromium && "Playwright is not installed";

test("a delayed background snapshot cannot overwrite a selected home", {skip}, async () => {
  await open();
  await page.getByRole("button",{name:"Select remote"}).click();
  await page.waitForFunction(() => document.querySelector("#state").textContent.includes('"title":"new"'));
  await page.evaluate(() => window.finishOldRemote());
  await page.waitForTimeout(50);
  assert.equal((await state()).hosts.find(h => h.key === "remote").title, "new");
});

test("failed and out-of-order registry reads preserve the selected home and do not resurrect removed homes", {skip}, async () => {
  await open();
  await page.getByRole("button",{name:"Select remote"}).click();
  await page.waitForFunction(() => document.querySelector("#state").textContent.includes('"title":"new"'));
  await page.evaluate(() => {window.failRegistry = true; window.registryChanged();});
  await page.waitForFunction(() => document.querySelector("#state").textContent.includes("registry unavailable"));
  assert.equal((await state()).host, "remote");
  await page.evaluate(() => {window.failRegistry = false; window.deferRegistry = true; window.registryChanged(); window.registryChanged();});
  await page.waitForFunction(() => window.registryReplies?.length === 2);
  await page.evaluate(() => {window.registryReplies[1]([]);});
  await page.waitForFunction(() => JSON.parse(document.querySelector("#state").textContent).hosts.length === 1);
  await page.evaluate(() => {window.registryReplies[0]([{workspaceId:"remote",label:"Remote",origin:"http://remote"}]);});
  await page.waitForTimeout(50);
  assert.equal((await state()).hosts.length, 1);
});

test("Bot settings wait for the role before exposing editable fields", {skip}, async () => {
  await open();
  assert.equal(await page.locator('[name="bot_name"]').count(), 0);
  await page.evaluate(() => window.finishSoul());
  await page.locator('[name="bot_name"]').fill("Edited");
  assert.equal(await page.locator('[name="bot_name"]').inputValue(), "Edited");
  assert.equal(await page.locator('[name="bot_soul"]').inputValue(), "Original role");
});

test("a terminal that starts after opening clears its empty message", {skip}, async () => {
  await open();
  await page.getByRole("button",{name:"Show terminal"}).click();
  await page.getByText("A new session starts when there is a message to handle.").waitFor();
  await page.evaluate(() => {window.live = true;});
  await page.locator(".xterm").waitFor();
  await page.waitForFunction(() => !document.querySelector(".drawer-empty"));
  assert.equal(await page.getByRole("toolbar", {name:"Terminal keys"}).count(), 1);
});
