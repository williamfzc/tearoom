// Format-6 desktop browser checks: minimalist main loop, empty workspace entry, Bots, Projects, Tasks, Wakes, and Workers.
// The harness owns only the outside IPC boundary; every assertion drives the
// production renderer through Playwright and keeps lifecycle writes observable.
import assert from "node:assert/strict";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { browserOptions, loadChromium, startUiServer } from "./browser-support.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const UI = resolve(process.argv[2] || join(here, "..", "app", "ui"));
const chromium = await loadChromium("desktop-chat");
const browserLaunch = browserOptions(chromium);
const { server, baseUrl } = await startUiServer(UI);
const failures = [];

function check(name, condition, detail = "") {
  assert.ok(condition, `${name}${detail ? ` — ${detail}` : ""}`);
  console.log(`PASS ${name}`);
}

function field(page, ...selectors) {
  return page.locator(selectors.join(", ")).first();
}

function button(page, names) {
  const pattern = names instanceof RegExp ? names : new RegExp(`^(?:${names.join("|")})$`, "i");
  return page.getByRole("button", { name: pattern }).first();
}

async function runScenario(name, body, options = {}) {
  const browser = await chromium.launch({ ...browserLaunch, headless: true });
  const context = await browser.newContext({
    viewport: options.viewport || { width: 1280, height: 820 },
    colorScheme: options.colorScheme || "dark",
    reducedMotion: options.reducedMotion ? "reduce" : "no-preference",
  });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const errors = [];
  const debug = Boolean(process.env.TEAROOM_DEBUG);
  await context.addInitScript(() => {
    window.addEventListener("unhandledrejection", (event) => console.error("UNHANDLED", String(event.reason?.stack || event.reason)));
  });
  await context.addInitScript(() => {
    const state = {
      initialized: false, nextBot: 1, nextProject: 1, nextTask: 1, nextWorker: 1,
      bots: [], projects: [], tasks: [], workers: [], projectRecords: new Map(),
      taskRecords: new Map(), files: new Map(), calls: [], panels: new Map(), idempotency: new Map(),
      failNextProjectSend: false, stall: null,
    };
    const callbacks = new Map();
    let callbackSeq = 1;
    const now = () => new Date().toISOString();
    const recordKey = (kind, id) => `${kind}:${id}`;
    const records = (kind, id) => {
      const key = recordKey(kind, id);
      const map = kind === "project" ? state.projectRecords : state.taskRecords;
      if (!map.has(key)) map.set(key, []);
      return map.get(key);
    };
    const bot = (id) => state.bots.find((item) => item.id === id);
    const project = (id) => state.projects.find((item) => item.id === id);
    const task = (id) => state.tasks.find((item) => item.id === id);
    const projectTasks = (id) => state.tasks.filter((item) => item.projectId === id);
    const projectTasksForBot = (botId) => {
      const ids = state.projects.filter((item) => item.bots.includes(botId)).map((item) => item.id);
      return state.tasks.filter((item) => ids.includes(item.projectId));
    };
    const syncProject = (item) => {
      const tasks = projectTasks(item.id);
      item.tasks = tasks;
      item.counts = Object.fromEntries(["todo", "in_progress", "waiting", "delivered", "canceled"]
        .map((status) => [status, tasks.filter((entry) => entry.status === status).length]));
      item.projectNeeds ||= [];
      item.needsYou = [...item.projectNeeds, ...tasks.flatMap((entry) => (entry.needsYou || []).filter((reason) => reason?.reason !== "ask"))];
      item.counts.needsYou = item.needsYou.length;
      item.openAsks ||= [];
      item.openWakes ||= [];
    };
    const addRecord = (kind, id, author, content) => {
      const list = records(kind, id);
      const record = { scope: id, seq: list.length + 1, author, at: now(), content };
      list.push(record);
      return record;
    };
    const clearReason = (item, reason) => {
      if (item.projectId) {
        item.needsYou = (item.needsYou || []).filter((value) => (typeof value === "string" ? value : value.reason) !== reason);
        syncProject(project(item.projectId));
      } else {
        item.projectNeeds = (item.projectNeeds || []).filter((value) => (typeof value === "string" ? value : value.reason) !== reason);
        syncProject(item);
      }
    };
    const addReason = (item, reason) => {
      const key = typeof reason === "string" ? reason : reason.reason;
      const target = item.projectId ? (item.needsYou ||= []) : (item.projectNeeds ||= []);
      if (!(target || []).some((value) => (typeof value === "string" ? value : value.reason) === key)) target.push(reason);
      if (item.projectId) syncProject(project(item.projectId)); else syncProject(item);
    };
    const snapshot = () => ({
      initialized: state.initialized, home: "/tmp/tearoom-format6",
      workspaceTags: [...new Set(state.tasks.flatMap((item) => item.tags))].sort(),
      bots: state.bots.map((item) => ({ ...item,
        projects: state.projects.filter((p) => p.bots.includes(item.id)).map((p) => ({ id: p.id, number: p.number, title: p.title })),
        activeCount: projectTasksForBot(item.id).filter((t) => !["delivered", "canceled"].includes(t.status)).length,
        needsYouCount: projectTasksForBot(item.id).filter((t) => t.needsYou?.length).length,
      })),
      projects: state.projects.map((item) => ({ ...item,
        tasks: projectTasks(item.id).map((t) => ({ ...t })),
        bots: [...item.bots],
      })),
    });
    const detailProject = (id) => {
      const item = project(id);
      syncProject(item);
      // Match real Rust project_detail: tasks on project_detail are raw Store rows
      // without live needsYou/workers, which arrive on workspace_snapshot.
      const rawTasks = projectTasks(id).map((t) => ({ id: t.id, number: t.number, project_id: t.projectId, title: t.title, description: t.description, status: t.status, status_note: t.statusNote || "", tags: t.tags }));
      return { ...item, tasks: rawTasks, bots: [...item.bots], botSessions: item.bots.map((botId) => ({ id: botId, bot: botId, name: bot(botId)?.name || botId, panel: `${id}:${botId}`, live: Boolean(state.panels.get(`${id}:${botId}`)?.live), status: state.panels.get(`${id}:${botId}`)?.state || null, attention: item.attention?.botId === botId ? "Knock retries exhausted" : "", unread: item.attention?.botId === botId ? 1 : 0, observed: true })) };
    };
    const detailTask = (id) => ({ ...task(id), workers: state.workers.filter((item) => item.taskId === id).map((item) => ({ ...item })) });

    window.__STATE__ = state;
    window.__MOCK__ = {
      ask(projectId, text, options = []) {
        const item = project(projectId);
        const rec = addRecord("project", projectId, item.bots[0], { text, mentions: ["owner"], ask: { options } });
        item.openAsks = [...(item.openAsks || []), { seq: rec.seq, author: item.bots[0], text, options }];
        addReason(item, { reason: "ask", bot: item.bots[0], seq: rec.seq, text });
        return rec.seq;
      },
      wake(projectId, text = "Run nightly checks", schedule = "in 5m") {
        const item = project(projectId);
        const rec = addRecord("project", projectId, item.bots[0], { wake: { text, schedule: { kind: "in", seconds: 600 }, status: "open" } });
        item.openWakes = [...(item.openWakes || []), { seq: rec.seq, text, schedule: { kind: "in", seconds: 600 }, status: "open" }];
        return rec.seq;
      },
      attention(projectId, botId) {
        const item = project(projectId);
        item.attention = { botId, retries: 3, unread: 1 };
        addReason(item, { reason: "attention", bot: botId, text: "Knock retries exhausted" });
      },
      settleWorker(workerId, workerState = "empty", diagnosticTail = "permission denied\ncommand exited 1", reportText = "", durationMs = 726000) {
        const item = state.workers.find((entry) => entry.id === workerId);
        const end = Date.now();
        item.startedMs = end - durationMs;
        item.started_ms = item.startedMs;
        item.finishedMs = end;
        item.finished_ms = end;
        item.state = workerState; item.diagnosticTail = diagnosticTail; item.diagnostic_tail = diagnosticTail;
        if (reportText) {
          const rec = addRecord("task", item.taskId, workerId, { type: "worker_report", text: reportText });
          item.resultSeq = rec.seq; item.result_seq = rec.seq;
        } else {
          item.resultSeq = null; item.result_seq = null;
        }
      },
      setPanel(key, stateName, reason = "", live = true) { state.panels.set(key, { state: stateName, reason, live }); },
      addNeedsYou(taskId, reason) { addReason(task(taskId), reason); },
      noteTask(taskId, text) { addRecord("task", taskId, "owner", { type: "note", text }); },
      stallNext(command, ms = 3500, message = "mutation refused") { state.stall = { command, ms, message }; },
      failNextSend() { state.failNextProjectSend = true; },
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback(fn) { const id = callbackSeq++; callbacks.set(id, fn); return id; },
      async invoke(command, args = {}) {
        state.calls.push({ cmd: command, args });
        if (state.stall?.command === command) {
          const stall = state.stall;
          state.stall = null;
          await new Promise((resolve) => setTimeout(resolve, stall.ms));
          throw new Error(stall.message);
        }
        if (command === "available_agents") return { agents: [
          { id: "pi", name: "Pi", installed: true, configured: true, detectedModel: "GLM-5.3-Flash", models: ["GLM-5.3-Flash", "GLM-5.3"], baseCommand: ["pi"], command: ["pi", "--model", "GLM-5.3-Flash"] },
          { id: "codex", name: "Codex", installed: true, configured: true, detectedModel: "gpt-6.2-sol", models: ["gpt-6.2-sol", "gpt-6-luna"], baseCommand: ["codex", "--no-daemon"], command: ["codex", "--no-daemon", "--model", "gpt-6.2-sol"] },
        ] };
        if (command === "workspace_snapshot") return snapshot();
        if (command === "bot_create") {
          state.initialized = true;
          const id = `${String(args.name).toLowerCase().replace(/[^a-z0-9]+/g, "-")}-11112222`;
          const item = { id, name: args.name, command: args.command, home: `/tmp/tearoom-format6/bots/${id}`, purpose: String(args.soul || "").split("\n").find((line) => line.trim() && !line.startsWith("#")) || "Builds and verifies changes." };
          state.bots.push(item); state.files.set(id, { "SOUL.md": args.soul || "# Bot\n\nBuilds.", "MEMORY.md": "# Memory\n", "AGENTS.md": "# Generated\n" }); return item;
        }
        if (command === "bot_update") {
          const item = bot(args.bot);
          if (args.name) item.name = args.name;
          if (args.command) item.command = args.command;
          if (args.soul !== undefined) { const map = state.files.get(args.bot); if (map) map["SOUL.md"] = args.soul; }
          return item;
        }
        if (command === "bot_files_list") { const map = state.files.get(args.bot) || {}; return { botId: args.bot, files: Object.keys(map).map((path) => ({ path, readonly: ["AGENTS.md", "CLAUDE.md"].includes(path) })) }; }
        if (command === "bot_file_read") { const map = state.files.get(args.bot) || {}; return { path: args.path, readonly: args.path === "AGENTS.md", content: map[args.path] || "" }; }
        if (command === "bot_file_write") { state.files.get(args.bot)[args.path] = args.content; return { saved: true }; }
        if (command === "project_create") {
          const id = `project-${state.nextProject++}`;
          const item = { id, number: state.nextProject - 1, title: args.title, bots: [...args.bots], tasks: [], counts: {}, needsYou: [], projectNeeds: [], openAsks: [], openWakes: [], attention: null };
          state.projects.push(item); records("project", id); syncProject(item); return item;
        }
        if (command === "project_update") {
          const item = project(args.project);
          if (args.title) item.title = args.title;
          for (const id of args.addBots || []) if (!item.bots.includes(id)) item.bots.push(id);
          for (const id of args.removeBots || []) item.bots = item.bots.filter((member) => member !== id);
          return item;
        }
        if (command === "project_detail") return detailProject(args.project);
        if (command === "project_records") return { records: records("project", args.project).filter((entry) => entry.seq > (args.after || 0)) };
        if (command === "project_send") {
          const item = project(args.project);
          const to = args.to || (args.quiet ? [] : item.bots.length === 1 ? [item.bots[0]] : []);
          const content = typeof args.json === "string" ? JSON.parse(args.json) : (args.json || { text: args.text, mentions: to });
          if (args.idempotencyKey && state.idempotency.has(args.idempotencyKey)) return state.idempotency.get(args.idempotencyKey);
          const rec = addRecord("project", item.id, args.as || "owner", content);
          if (content.wake?.cancel && args.replyTo != null) item.openWakes = (item.openWakes || []).filter((wake) => wake.seq !== Number(args.replyTo));
          else if (content.wake || content.type === "wake") item.openWakes = [...(item.openWakes || []), { seq: rec.seq, ...(content.wake || content) }];
          if (content.ask || content.type === "ask" || to.includes("owner")) { item.openAsks = [...(item.openAsks || []), { seq: rec.seq, text: content.text || args.text, options: content.ask?.options || [] }]; addReason(item, "ask"); }
          if (args.replyTo != null) { item.openAsks = (item.openAsks || []).filter((ask) => ask.seq !== Number(args.replyTo)); if (!item.openAsks.length) clearReason(item, "ask"); }
          if (args.idempotencyKey) state.idempotency.set(args.idempotencyKey, rec);
          if (state.failNextProjectSend) { state.failNextProjectSend = false; throw new Error("lost response after commit"); }
          return rec;
        }
        if (command === "wake_cancel") {
          const item = project(args.project);
          item.openWakes = (item.openWakes || []).filter((wake) => wake.seq !== Number(args.wakeSeq));
          return { canceled: true, wakeSeq: Number(args.wakeSeq) };
        }
        if (command === "task_create") {
          const id = `task-${state.nextTask++}`;
          const ts = now();
          const item = { id, number: state.nextTask - 1, projectId: args.project, project_id: args.project, projectTitle: project(args.project).title, title: args.title, description: args.description || "", tags: args.tags || [], status: "todo", statusNote: "", status_note: "", needsYou: [], filesDir: `/tmp/tearoom-format6/tasks/${id}/files`, files: ["walkthrough.html"], created: ts, updated: ts };
          state.tasks.push(item); addRecord("task", id, "owner", { type: "task_created", title: item.title }); syncProject(project(args.project)); return item;
        }
        if (command === "task_detail") return detailTask(args.task);
        if (command === "task_records") return { records: records("task", args.task).filter((entry) => entry.seq > (args.after || 0)) };
        if (command === "task_update") { const item = task(args.task); Object.assign(item, { title: args.title || item.title, description: args.description ?? item.description, updated: now() }); if (args.addTags) item.tags = [...new Set([...item.tags, ...args.addTags])]; if (args.removeTags) item.tags = item.tags.filter((tag) => !args.removeTags.includes(tag)); return item; }
        if (command === "task_status") { const item = task(args.task); item.status = args.set === "reopened" ? "in_progress" : args.set; item.statusNote = args.text || ""; item.status_note = item.statusNote; item.updated = now(); addRecord("task", item.id, args.as || "owner", { type: "task_status", status: item.status, text: item.statusNote }); syncProject(project(item.projectId)); return item; }
        if (command === "task_note") { return addRecord("task", args.task, args.as || "owner", { type: "note", text: args.text }); }
        if (command === "task_delete") {
          const item = task(args.task);
          state.tasks = state.tasks.filter((row) => row.id !== args.task);
          if (item) syncProject(project(item.projectId));
          return { deleted: args.task };
        }
        if (command === "worker_list") return { workers: state.workers.filter((item) => !args.task || item.taskId === args.task).map((item) => ({ ...item })) };
        if (command === "worker_spawn") {
          const item = task(args.task); if (item.status === "todo") item.status = "in_progress";
          item.updated = now();
          const startedMs = Date.now() - 45000;
          const worker = { id: `worker-${state.nextWorker++}`, taskId: item.id, task_id: item.id, state: "running", command: args.command || [args.agent || "pi"], prompt: args.prompt, cwd: args.cwd || item.filesDir, startedMs, started_ms: startedMs, finishedMs: null, finished_ms: null, resultSeq: null, result_seq: null, diagnosticTail: null, diagnostic_tail: null, panel: `worker-${state.nextWorker - 1}` };
          state.workers.push(worker); item.workers = state.workers.filter((entry) => entry.taskId === item.id); addRecord("task", item.id, "tearoom", { type: "worker_spawn", worker_id: worker.id }); syncProject(project(item.projectId)); return worker;
        }
        if (command === "worker_stop") { const item = state.workers.find((entry) => entry.id === args.worker); item.state = "canceled"; item.stopReason = args.reason || "Stopped by owner"; return item; }
        if (command === "worker_show") return state.workers.find((item) => item.id === args.worker);
        if (command === "reset_knock") { const item = [...state.panels.values()][0]; if (item) item.state = "ready"; return { ok: true }; }
        if (command === "project_restart") return { ok: true, project: args.project, bot: args.bot };
        if (command === "panel_info") {
          const key = args.worker ? `worker:${args.worker}` : `${args.project}:${args.bot}`;
          const info = state.panels.get(key) || { panel: "demo", live: true, state: "ready", status: "ready" };
          return { panel: info.panel || "demo", live: info.live !== false, status: info.state || info.status || "ready", reason: info.reason || "", session: key };
        }
        if (command === "attach_panel") return { session: 1, panel: "tr-demo" };
        if (["terminal_write", "terminal_resize", "detach_panel", "project_files_open", "task_files_open"].includes(command)) return {};
        if (command === "task_file_preview") return args.file?.endsWith(".html") ? { kind: "html", file: args.file, html: "<h2>Walkthrough</h2>" } : { kind: "unsupported", file: args.file };
        return {};
      },
    };
  });

  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(String(error)));
  page.on("console", (message) => { if (debug && message.type() === "error") console.log(`   console.error ${message.text()}`); });
  try { await body(page); check(`${name}: zero page errors`, errors.length === 0, errors.join("; ")); }
  catch (error) {
    failures.push(`${name}: ${error.message}`); console.error(`FAIL ${name}: ${error.message}`);
    if (debug) { console.log("   calls:", JSON.stringify(await page.evaluate(() => window.__STATE__?.calls.slice(-8)).catch(() => null))); console.log("   visible:", (await page.locator("body").innerText().catch(() => "")).slice(0, 800)); }
  } finally { await browser.close(); }
}

async function openWorkspace(page) {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#app:not([hidden])");
  await page.waitForSelector("#workspace-view:not([hidden])");
}

async function createBotViaModal(page) {
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");
  await page.waitForFunction(() => document.querySelector("#modal-host textarea[name='launch_command']")?.value.includes("pi"));
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
}

async function setupBotAndProject(page, title = "New Project") {
  await openWorkspace(page);
  await page.locator(".home-empty").getByRole("button", { name: "New Bot", exact: true }).click();
  await createBotViaModal(page);
  await page.waitForFunction(() => document.querySelector(".home-empty")?.textContent.includes("No projects yet"));
  await page.locator(".home-empty").getByRole("button", { name: "New Project", exact: true }).click();
  await page.waitForSelector("#project-composer");
  await field(page, "#project-composer input[name='title']", "#project-composer input").fill(title);
  await button(page, /Create Project/).click();
  await page.waitForFunction((text) => document.querySelector("#workspace-view")?.textContent.includes(text), title);
  await page.waitForFunction(() => document.activeElement?.name === "project_message", null, { timeout: 5000 });
}

async function createProject(page, title) {
  await page.locator("#add-project-btn").click();
  await page.waitForSelector("#project-composer");
  await field(page, "#project-composer input[name='title']", "#project-composer input").fill(title);
  await button(page, /Create Project/).click();
  await page.waitForFunction((text) => document.querySelector("#workspace-view")?.textContent.includes(text), title);
}

async function openProject(page, projectId) {
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view .view-switch");
  const chatTab = page.locator('#workspace-view .view-tab[data-view="thread"]');
  if ((await chatTab.getAttribute("aria-selected")) !== "true") await chatTab.click();
  await page.waitForSelector("#workspace-view textarea[name='project_message']");
}

async function openBoard(page, projectId) {
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view .view-switch");
  const taskTab = page.locator('#workspace-view .view-tab[data-view="board"]');
  if ((await taskTab.getAttribute("aria-selected")) !== "true") await taskTab.click();
  await page.waitForSelector("#workspace-view .task-board");
}

async function createTask(page, title, description = "") {
  await page.locator('#workspace-view summary[aria-label="Project menu"]').click();
  await page.getByRole("button", { name: "New task", exact: true }).click();
  await page.waitForSelector("#task-composer");
  const before = await page.evaluate(() => window.__STATE__.calls.filter((call) => call.cmd === "task_create").length);
  await field(page, "#task-composer input[name='title']").fill(title);
  if (description) await field(page, "#task-composer textarea[name='description']").fill(description);
  await page.getByRole("button", { name: "Create Task", exact: true }).click();
  await page.waitForFunction((count) => window.__STATE__.calls.filter((call) => call.cmd === "task_create").length > count, before);
  await page.waitForSelector("#side-peek:not([hidden])");
}

await runScenario("empty home -> Bots -> Project -> Chat & Tasks", async (page) => {
  await openWorkspace(page);
  check("fresh launch skips forced Bot gate and enters workspace directly",
    await page.locator("#onboarding").count() === 0
    && (await page.locator("#rail-projects").textContent()).includes("No projects")
    && (await page.locator(".home-empty").textContent()).includes("New Bot"));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-empty-dark.png" });

  await page.locator("#add-project-btn").click();
  await page.waitForSelector("#project-composer");
  check("creating a Project with zero Bots cleanly prompts for New Bot",
    (await page.locator("#project-composer").textContent()).includes("Create a Bot first"));
  await page.keyboard.press("Escape");

  await page.locator("#rail-bots-btn").click();
  await page.waitForSelector("#workspace-view .bot-page");
  check("empty Bots page invites creating the first Bot",
    (await page.locator("#workspace-view .bot-page").textContent()).includes("No bots yet"));
  await page.getByRole("button", { name: "+ New Bot", exact: true }).click();
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");
  await page.waitForFunction(() => document.querySelector("#modal-host select[name='bot_model']")?.value === "GLM-5.3-Flash");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-bot-create-dark.png" });
  await page.locator("#modal-host select[name='bot_model']").selectOption("GLM-5.3");
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForFunction(() => document.querySelector("#workspace-view .bot-page input[name='bot_name']")?.value === "pi");
  check("Bot creation respects chosen Model and sets --model flag",
    await page.evaluate(() => JSON.stringify(window.__STATE__.bots[0].command) === JSON.stringify(["pi", "--model", "GLM-5.3"])));
  await page.locator("#workspace-view select[name='bot_model']").selectOption("GLM-5.3-Flash");
  await field(page, "#workspace-view textarea[name='bot_soul']").fill("Lead dispatch coordinator.");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => JSON.stringify(window.__STATE__.bots[0].command) === JSON.stringify(["pi", "--model", "GLM-5.3-Flash"]));
  check("Bot page edits Agent model and Role (SOUL.md) cleanly",
    (await page.locator("#workspace-view .bot-tab-model").textContent()).includes("Pi · GLM-5.3-Flash")
    && await page.evaluate(() => window.__STATE__.files.get(window.__STATE__.bots[0].id)["SOUL.md"].includes("Lead dispatch coordinator"))
    && await page.locator("#workspace-view .bot-files").count() === 0
    && await page.locator("#workspace-view .bot-attention").count() === 0);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-bot-dark.png" });

  await createProject(page, "New Project");
  await page.waitForFunction(() => document.activeElement?.name === "project_message", null, { timeout: 5000 });
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const projectId = await page.evaluate(() => window.__STATE__.projects[0].id);

  check("zero-task Project opens in Chat with focused composer",
    await page.locator("#workspace-view .view-switch .view-tab[data-view='thread'][aria-selected='true']").count() === 1
    && await page.evaluate(() => document.activeElement?.name === "project_message"));
  check("single-row Project header drops #number, subtitle, and duplicate buttons",
    (await page.locator("#workspace-view h1.room-title").textContent()) === "New Project"
    && await page.locator("#workspace-view .project-context").count() === 0
    && await page.locator(`#workspace-view .bot-trigger[data-bot-id="${botId}"]`).getAttribute("aria-label") === "Open @pi terminal — Not running");
  check("rail keeps only flat Projects and footer Bots (no search, no Needs-you group, no nested Tasks)",
    await page.locator("#rail-search").count() === 0
    && await page.locator("#rail-needs-group").count() === 0
    && await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).count() === 1
    && await page.locator("#rail-bots-btn").count() === 1);
  check("single-Bot Chat composer omits redundant recipient chips and hint text",
    await page.locator("#workspace-view .composer-hint").count() === 0
    && await page.locator("#workspace-view .composer-bot-chip").count() === 0);

  await page.locator('#workspace-view summary[aria-label="Project menu"]').click();
  const menuItems = await page.locator("#workspace-view .menu-panel .menu-item").allTextContents();
  check("1-Bot Project menu hides CLI links, files, and Manage Bots",
    JSON.stringify(menuItems) === JSON.stringify(["New task", "Open Bot terminal", "Delete Project"]));
  await page.getByRole("button", { name: "New task", exact: true }).click();
  await page.waitForSelector("#task-composer");
  await field(page, "#task-composer input[name='title']").fill("Ship storage");
  await field(page, "#task-composer textarea[name='description']").fill("Verify Format-6 storage");
  await page.getByRole("button", { name: "Create Task", exact: true }).click();
  await page.waitForSelector("#side-peek:not([hidden])");

  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  check("Task Side Peek omits stepper, expand button, Activity tab, and note dock",
    await page.locator("#side-peek .peek-nav").count() === 0
    && await page.locator("#side-peek .peek-tabs").count() === 0
    && await page.locator("#side-peek .peek-dock").count() === 0
    && (await page.locator("#side-peek .prop-list").textContent()).includes("Main chat"));
  await page.evaluate((id) => { window.__STATE__.tasks.find((t) => t.id === id).files = []; }, taskId);
  await page.waitForFunction(() => document.querySelector("#side-peek .outcome-section") === null, null, { timeout: 6000 });
  check("Outcome section is omitted when status_note, reports, and files are empty", true);
  await page.getByRole("button", { name: "Close Task", exact: true }).click();

  await page.evaluate(([id, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", { project: id, as: bot, text: "## Plan\n\n- [x] Inspect **storage** ([spec](https://example.com))\n- [ ] Verify #1 (not PR #1)" }), [projectId, botId]);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .record-card");
  check("Chat renders clean text stream without avatars, sequence numbers, or Plan badges",
    (await page.locator("#workspace-view .record-card .record-author").textContent()) === "pi"
    && await page.locator("#workspace-view .record-avatar").count() === 0
    && await page.locator("#workspace-view .plan-badge").count() === 0
    && await page.locator("#workspace-view .record-card a[href='https://example.com']").count() === 1);
  await page.waitForSelector(`#workspace-view .task-card[data-task-id="${taskId}"]`);
  await page.locator(`#workspace-view .task-card[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.getByRole("button", { name: "Close Task", exact: true }).click();
  await page.waitForFunction((id) => document.activeElement?.dataset?.taskId === id, taskId);
  check("closing the peek returns focus to the Thread Task card", await page.evaluate(() => document.activeElement?.classList.contains("task-card")));

  const chatBox = page.locator("#workspace-view textarea[name='project_message']");
  await chatBox.fill("Dispatch parallel checks");
  await chatBox.press("Enter");
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "project_send" && call.args.text === "Dispatch parallel checks"));
  check("Enter submits composer message directly", true);

  await createTask(page, "Review WAL recovery", "Ensure atomic status transitions never drift");
  const task2Id = await page.evaluate(() => window.__STATE__.tasks[1].id);
  await page.evaluate(async ([t1, t2]) => {
    window.__MOCK__.addNeedsYou(t1, { reason: "blocked", worker: "w-live1" });
    await window.__TAURI_INTERNALS__.invoke("task_status", { task: t2, set: "waiting", text: "Waiting on nightly benchmark" });
    const w = await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: t1, agent: "codex", prompt: "Verify WAL and storage invariants" });
    window.__MOCK__.settleWorker(w.id, "done", "", "Storage WAL checks passed with **0** regressions.");
  }, [taskId, task2Id]);

  await openBoard(page, projectId);
  await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek .outcome-report");
  check("Tasks overview uses clean hairline groups without board filter toolbar or tags",
    await page.locator("#workspace-view .board-tools").count() === 0
    && await page.locator("#workspace-view .tag-line").count() === 0
    && await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"][aria-current="true"]`).count() === 1
    && await page.locator("#workspace-view .task-group").count() >= 2);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-tasks-dark.png" });

  await page.locator("#side-peek .prop-link").click();
  await page.waitForSelector("#workspace-view .record-card.record-highlight");
  check("Source back-link jumps back to Chat and highlights originating record",
    (await page.locator("#workspace-view .record-card.record-highlight").getAttribute("data-seq")) === "1");
  await page.locator(`#workspace-view .task-card[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-chat-dark.png" });
}, { viewport: { width: 1280, height: 820 } });

await runScenario("Project ask + Wake + runtime attention", async (page) => {
  await setupBotAndProject(page, "Operations");
  const projectId = await page.evaluate(() => window.__STATE__.projects[0].id);
  await page.evaluate(async () => {
    await window.__TAURI_INTERNALS__.invoke("bot_create", { name: "Reviewer", command: ["codex"] });
  });
  await openProject(page, projectId);
  await page.locator('#workspace-view summary[aria-label="Project menu"]').click();
  check("1-Bot Project still shows Manage Bots when workspace has >1 Bot",
    (await page.locator("#workspace-view .menu-panel .menu-item").allTextContents()).includes("Manage Bots"));
  await page.locator('#workspace-view summary[aria-label="Project menu"]').click();
  await page.evaluate(async (id) => {
    const rev = window.__STATE__.bots.find((b) => b.name === "Reviewer");
    await window.__TAURI_INTERNALS__.invoke("project_update", { project: id, addBots: [rev.id] });
  }, projectId);
  await openProject(page, projectId);
  check("multi-Bot composer defaults to first Bot chip (never quiet by accident)",
    (await page.locator("#workspace-view .composer-bot-chip[aria-pressed='true']").textContent()) === "@pi");

  const composer = page.locator("#workspace-view textarea[name='project_message']");
  await composer.fill("@rev"); await composer.press("ArrowDown"); await composer.press("Enter");
  await page.waitForFunction(() => document.querySelector("#workspace-view .composer-bot-chip[aria-pressed='true']")?.textContent === "@Reviewer");
  check("multi-Bot composer resolves keyboard mention autocomplete",
    (await page.locator("#workspace-view .composer-bot-chip[aria-pressed='true']").textContent()) === "@Reviewer");

  await page.evaluate(([id, botId]) => window.__MOCK__.setPanel(`${id}:${botId}`, "working"), [projectId, await page.evaluate(() => window.__STATE__.bots[0].id)]);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .thread-working");
  check("Chat shows calm inline working status when Bot panel is working",
    (await page.locator("#workspace-view .thread-working").textContent()).includes("@pi is working"));

  await page.evaluate(() => window.__MOCK__.failNextSend());
  const message = page.locator("#workspace-view textarea[name='project_message']");
  await message.fill("Pending delivery");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForFunction(() => document.querySelector("#workspace-notice")?.textContent.includes("lost response after commit"));
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.filter((call) => call.cmd === "project_send" && call.args.text === "Pending delivery").length === 2);
  check("pending Project send retry reuses idempotency key and commits once", await page.evaluate((id) => {
    const calls = window.__STATE__.calls.filter((call) => call.cmd === "project_send" && call.args.text === "Pending delivery");
    const recs = window.__STATE__.projectRecords.get(`project:${id}`).filter((r) => r.content?.text === "Pending delivery");
    return calls.length === 2 && calls[0].args.idempotencyKey === calls[1].args.idempotencyKey && recs.length === 1;
  }, projectId));

  const askSeq = await page.evaluate((id) => window.__MOCK__.ask(id, "Deploy now or after review?", ["Now", "After review"]), projectId);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .ask-card");
  const optionBoxes = await page.locator("#workspace-view .ask-options .ask-option").evaluateAll((nodes) => nodes.map((node) => {
    const rect = node.getBoundingClientRect();
    return { width: rect.width, top: Math.round(rect.top) };
  }));
  check("ask options sit in one equal-width row", optionBoxes.length === 2 && optionBoxes.every((b) => Math.abs(b.width - optionBoxes[0].width) <= 1 && b.top === optionBoxes[0].top));
  await page.locator("#workspace-view .ask-option").first().click();
  await page.waitForFunction(([id, seq]) => window.__STATE__.calls.some((call) => call.cmd === "project_send" && call.args.project === id && call.args.replyTo === seq), [projectId, askSeq]);
  check("answering an ask replies by Record reference", true);

  const wakeSeq = await page.evaluate((id) => window.__MOCK__.wake(id, "run smoke tests", "in 10m"), projectId);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .wake-card");
  await page.locator("#workspace-view .wake-card button").click();
  await page.waitForFunction(([id, seq]) => window.__STATE__.calls.some((call) => call.cmd === "wake_cancel" && call.args.project === id && call.args.wakeSeq === seq), [projectId, wakeSeq]);
  check("Wake cancellation uses its Record reference", true);

  await page.evaluate(([id, botId]) => window.__MOCK__.attention(id, botId), [projectId, await page.evaluate(() => window.__STATE__.bots[0].id)]);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .attention-banner");
  await button(page, /Retry knock/).click();
  await page.waitForFunction((id) => window.__STATE__.calls.some((call) => call.cmd === "reset_knock" && call.args.project === id && call.args.bot), projectId);
  check("attention retry targets the affected Bot session", true);
}, { viewport: { width: 1280, height: 820 } });

await runScenario("Workers -> Split View terminal -> Done collapsed disclosure", async (page) => {
  await setupBotAndProject(page);
  const projectId = await page.evaluate(() => window.__STATE__.projects[0].id);
  await createTask(page, "Compile artifact", "Build the artifact from the storage spec");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  // Deliverable preview expands, is sandboxed, and survives the 3-second poll.
  const preview = page.getByRole("button", { name: /walkthrough\.html/ });
  await preview.click();
  await page.waitForSelector("iframe.preview-html-frame");
  check("HTML deliverable preview is sandboxed", await page.locator("iframe.preview-html-frame").getAttribute("sandbox") === "");
  await page.evaluate((t) => window.__MOCK__.noteTask(t, "poll refresh check"), taskId);
  await page.waitForTimeout(3300);
  check("deliverable preview stays open across 3-second poll", await page.locator("#side-peek iframe.preview-html-frame").isVisible());

  // Spawn worker via backend IPC (hidden from default UI) and control it in Side Peek.
  const workerId = await page.evaluate(async (t) => {
    const w = await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: t, agent: "pi", prompt: "Build and report the artifact" });
    return w.id;
  }, taskId);
  await openBoard(page, projectId);
  await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"]`).click();
  await page.waitForSelector(`#side-peek .worker-row[data-worker-id="${workerId}"]`);
  check("Workers section renders directly without tab switch and shows duration",
    await page.locator("#side-peek .worker-duration").count() === 1
    && await page.getByRole("button", { name: "Spawn worker", exact: true }).count() === 0);

  await page.getByRole("button", { name: "Open Worker terminal", exact: true }).click();
  await page.waitForSelector("#drawer:not([hidden])");
  const rects = await page.evaluate(() => ({
    main: document.getElementById("main").getBoundingClientRect().toJSON(),
    drawer: document.getElementById("drawer").getBoundingClientRect().toJSON(),
  }));
  check("desktop terminal sits in true Split View beside main workspace",
    rects.main.width > 400 && rects.drawer.width > 300 && rects.main.right <= rects.drawer.left + 1);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-terminal-split-dark.png" });

  await page.keyboard.press("Escape");
  check("first Escape closes Worker terminal while preserving Task peek", await page.locator("#drawer").isHidden() && await page.locator("#side-peek").isVisible());

  await page.locator(`#side-peek .worker-row[data-worker-id="${workerId}"] button.danger-btn`).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "worker_stop"));
  await page.evaluate((id) => window.__MOCK__.settleWorker(id, "empty", "permission denied\ncommand exited 1", "Verified with 0 regressions."), workerId);
  await page.evaluate((t) => window.__MOCK__.addNeedsYou(t, { reason: "blocked", worker: "w-blk" }), taskId);
  await openBoard(page, projectId);
  await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek details.diagnostic");
  check("Side Peek surfaces blocked Open terminal, Outcome report, and diagnostic tail",
    await page.locator("#side-peek .needs-strip").getByRole("button", { name: "Open terminal" }).count() === 1
    && (await page.locator("#side-peek .outcome-report").textContent()).includes("Verified with 0 regressions")
    && (await page.locator("#side-peek details.diagnostic pre").textContent()).includes("permission denied"));

  await page.locator("#side-peek .peek-bar summary[aria-label='Task menu']").click();
  await page.getByRole("button", { name: "Edit", exact: true }).click();
  await page.waitForSelector("#side-peek .task-edit-form");
  check("Task Edit form omits tags input", await page.locator("#side-peek .task-edit-form input[name='tags']").count() === 0);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();

  await page.evaluate(async (id) => {
    for (let i = 0; i < 6; i++) {
      const created = await window.__TAURI_INTERNALS__.invoke("task_create", { project: id, title: `Deliverable ${i + 1}` });
      await window.__TAURI_INTERNALS__.invoke("task_status", { task: created.id, set: "delivered" });
    }
    for (let i = 0; i < 2; i++) {
      const created = await window.__TAURI_INTERNALS__.invoke("task_create", { project: id, title: `Withdrawn ${i + 1}` });
      await window.__TAURI_INTERNALS__.invoke("task_status", { task: created.id, set: "canceled" });
    }
  }, projectId);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view details.task-group");
  const doneGroup = page.locator("#workspace-view details.task-group", { hasText: "Done 6" });
  const canceledGroup = page.locator("#workspace-view details.task-group", { hasText: "Canceled 2" });
  check("Done and Canceled groups stay collapsed by default when active tasks exist",
    (await doneGroup.getAttribute("open")) === null && (await canceledGroup.getAttribute("open")) === null);
  await doneGroup.locator("summary").click();
  check("expanding Done caps at 5 rows initially and shows Show 1 more",
    await doneGroup.locator(".task-row").count() === 5
    && await doneGroup.getByRole("button", { name: "Show 1 more" }).count() === 1);
  await doneGroup.getByRole("button", { name: "Show 1 more" }).click();
  check("Show 1 more reveals remaining Done rows", await doneGroup.locator(".task-row").count() === 6);

  await page.evaluate(() => { document.querySelector("#workspace-view").firstElementChild.dataset.probe = "stale"; });
  await page.evaluate((id) => window.__TAURI_INTERNALS__.invoke("task_create", { project: id, title: "Poll churn" }), projectId);
  await page.waitForFunction(() => document.querySelector("#workspace-view").firstElementChild?.dataset.probe !== "stale", null, { timeout: 6000 });
  check("opened Done disclosure stays open across 3-second poll",
    await page.locator("#workspace-view details.task-group", { hasText: "Done 6" }).getAttribute("open") !== null);
}, { viewport: { width: 1280, height: 820 } });

await runScenario("mutation refusal survives the 3-second poll", async (page) => {
  await setupBotAndProject(page);
  await createTask(page, "Slow flip");
  const refusal = "task_status refused: gatekeeper locked the board";
  await page.evaluate((text) => window.__MOCK__.stallNext("task_status", 3500, text), refusal);
  await page.evaluate(() => setTimeout(() => window.__MOCK__.noteTask(window.__STATE__.tasks[0].id, "poll churn"), 300));
  await page.locator("#side-peek select[name='status']").selectOption("waiting");
  await page.evaluate(() => document.activeElement?.blur());
  await page.waitForFunction((text) => document.querySelector("#workspace-notice")?.textContent.includes(text), refusal, { timeout: 9000 });
  check("mutation refusal survives poll re-render", await page.locator("#workspace-notice").isVisible() && (await page.locator("#workspace-notice").textContent()).includes(refusal));
  await page.locator("#workspace-view h1.room-title").click();
  await page.keyboard.press("Escape");
  check("Escape cancels the title rename without closing the peek", await page.locator("#workspace-view h1.room-title").count() === 1 && await page.locator("#side-peek").isVisible() && (await page.locator("#workspace-notice").textContent()).includes(refusal));
});

await runScenario("narrow and reduced-motion terminal surface", async (page) => {
  await setupBotAndProject(page);
  check("reduced motion is honored", await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches));
  const terminal = page.locator("#workspace-view .bot-trigger").first();
  check("Project exposes a quiet Bot terminal trigger", await terminal.count() === 1);
  await terminal.click(); await page.waitForSelector("#drawer:not([hidden])");
  check("narrow terminal is an overlay", await page.evaluate(() => document.querySelector("#drawer")?.getBoundingClientRect().width > 0 && document.querySelector("#app")?.classList.contains("drawer-open")));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-narrow-light.png" });
  await page.keyboard.press("Escape");
}, { viewport: { width: 640, height: 900 }, reducedMotion: true, colorScheme: "light" });

await runScenario("light work canvas", async (page) => {
  await setupBotAndProject(page);
  await createTask(page, "Review the launch checklist", "Deliverables and Worker progress live in one focused peek.");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-tasks-light.png" });
  check("light canvas renders Tasks overview and Side Peek cleanly",
    await page.evaluate(() => matchMedia("(prefers-color-scheme: light)").matches)
    && (await page.locator("#side-peek .task-description").textContent()).includes("Deliverables"));
}, { viewport: { width: 1280, height: 820 }, colorScheme: "light" });

server.close();
if (failures.length) { console.error(`\nFailed ${failures.length} scenario(s):\n${failures.join("\n")}`); process.exit(1); }
console.log("\nAll desktop Format-6 browser checks passed.");
