// Format-6 desktop browser checks: Bots, Projects, Tasks, Wakes, and Workers.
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
      return { ...item, bots: [...item.bots], botSessions: item.bots.map((botId) => ({ id: botId, bot: botId, name: bot(botId)?.name || botId, panel: `${id}:${botId}`, live: Boolean(state.panels.get(`${id}:${botId}`)?.live), status: state.panels.get(`${id}:${botId}`)?.state || null, attention: item.attention?.botId === botId ? "Knock retries exhausted" : "", unread: item.attention?.botId === botId ? 1 : 0, observed: true })) };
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
      settleWorker(workerId, workerState = "empty", diagnosticTail = "permission denied\ncommand exited 1") {
        const item = state.workers.find((entry) => entry.id === workerId);
        item.state = workerState; item.diagnosticTail = diagnosticTail; item.diagnostic_tail = diagnosticTail; item.resultSeq = null; item.result_seq = null;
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
          { id: "pi", name: "Pi", installed: true, configured: true, detectedModel: "fast", command: ["pi", "--model", "fast"] },
          { id: "codex", name: "Codex", installed: true, configured: true, detectedModel: null, command: ["codex", "--no-daemon"] },
        ] };
        if (command === "workspace_snapshot") return snapshot();
        if (command === "bot_create") {
          state.initialized = true;
          const id = `${String(args.name).toLowerCase().replace(/[^a-z0-9]+/g, "-")}-11112222`;
          const item = { id, name: args.name, command: args.command, home: `/tmp/tearoom-format6/bots/${id}`, purpose: String(args.soul || "").split("\n").find((line) => line.trim() && !line.startsWith("#")) || "Builds and verifies changes." };
          state.bots.push(item); state.files.set(id, { "SOUL.md": args.soul || "# Bot\n\nBuilds.", "MEMORY.md": "# Memory\n", "AGENTS.md": "# Generated\n" }); return item;
        }
        if (command === "bot_update") { const item = bot(args.bot); if (args.name) item.name = args.name; if (args.command) item.command = args.command; return item; }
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
          const item = { id, number: state.nextTask - 1, projectId: args.project, project_id: args.project, projectTitle: project(args.project).title, title: args.title, description: args.description || "", tags: args.tags || [], status: "todo", statusNote: "", status_note: "", needsYou: [], filesDir: `/tmp/tearoom-format6/tasks/${id}/files`, files: ["walkthrough.html"] };
          state.tasks.push(item); addRecord("task", id, "owner", { type: "task_created", title: item.title }); syncProject(project(args.project)); return item;
        }
        if (command === "task_detail") return detailTask(args.task);
        if (command === "task_records") return { records: records("task", args.task).filter((entry) => entry.seq > (args.after || 0)) };
        if (command === "task_update") { const item = task(args.task); Object.assign(item, { title: args.title || item.title, description: args.description ?? item.description }); if (args.addTags) item.tags = [...new Set([...item.tags, ...args.addTags])]; if (args.removeTags) item.tags = item.tags.filter((tag) => !args.removeTags.includes(tag)); return item; }
        if (command === "task_status") { const item = task(args.task); item.status = args.set === "reopened" ? "in_progress" : args.set; item.statusNote = args.text || ""; addRecord("task", item.id, args.as || "owner", { type: "task_status", status: item.status, text: item.statusNote }); syncProject(project(item.projectId)); return item; }
        if (command === "worker_list") return { workers: state.workers.filter((item) => !args.task || item.taskId === args.task).map((item) => ({ ...item })) };
        if (command === "worker_spawn") {
          const item = task(args.task); if (item.status === "todo") item.status = "in_progress";
          const worker = { id: `worker-${state.nextWorker++}`, taskId: item.id, task_id: item.id, state: "running", command: args.command || [args.agent || "pi"], prompt: args.prompt, cwd: args.cwd || item.filesDir, resultSeq: null, result_seq: null, diagnosticTail: null, diagnostic_tail: null, panel: `worker-${state.nextWorker - 1}` };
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

async function openFirstRun(page) {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#onboarding:not([hidden])");
}

async function createFirstBotProject(page) {
  await button(page, /Create Bot and Project/).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "project_create"));
  await page.waitForSelector("#app:not([hidden])");
  await page.waitForSelector("#workspace-view:not([hidden])");
  await page.waitForFunction(() => document.querySelector("#workspace-view")?.textContent.includes("New Project"));
}

async function createProject(page, title) {
  await page.locator("#add-project-btn").click();
  await page.waitForSelector("#project-composer");
  await field(page, "#project-composer input[name='title']", "#project-composer input").fill(title);
  await button(page, /Create Project/).click();
  await page.waitForFunction((text) => document.querySelector("#workspace-view")?.textContent.includes(text), title);
}

async function createTask(page, title, description = "") {
  await page.locator("#workspace-view button[aria-label='New task']").click();
  await page.waitForSelector("#task-composer");
  await field(page, "#task-composer input[name='title']").fill(title);
  if (description) await field(page, "#task-composer textarea[name='description']").fill(description);
  await button(page, /Create Task/).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "task_create"));
  await page.waitForSelector("#side-peek:not([hidden])");
}

async function openProject(page, projectId) {
  await page.locator(`#rail-projects button[data-project-id="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view textarea[name='project_message']");
}

async function openBoard(page, projectId) {
  await openProject(page, projectId);
  await page.locator(`#rail-projects button[data-project-board="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view .task-board");
}

await runScenario("first run -> first Project -> first Task", async (page) => {
  await openFirstRun(page);
  check("first run is one setup screen", (await page.locator("#onboarding").textContent()).includes("Set up your first Bot"));
  check("first run does not create a hidden Project", await page.evaluate(() => window.__STATE__.projects.length === 0));
  check("detected Agent command is prefilled", await field(page, "#onboarding textarea[name='launch_command']").inputValue() === "pi --model fast");
  check("advanced settings stay off the first screen", await field(page, "#onboarding textarea[name='launch_command']").isHidden());
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-onboarding.png" });
  await createFirstBotProject(page);
  check("one confirmation creates exactly one Bot and one Project", await page.evaluate(() => window.__STATE__.bots.length === 1 && window.__STATE__.projects.length === 1));
  check("first run lands in the Project Thread with a composer", await page.locator("#workspace-view textarea[name='project_message']").count() === 1);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const projectId = await page.evaluate(() => window.__STATE__.projects[0].id);
  check("the Project header names the Bot session", (await page.locator(`#workspace-view .bot-avatar[data-bot-id="${botId}"]`).getAttribute("aria-label")).includes("Not running"));
  await createTask(page, "Ship storage", "Verify Format-6 storage");
  check("Task starts as To do without waking a Bot", await page.locator("#side-peek").textContent().then((text) => /To do/i.test(text)) && await page.evaluate(() => !window.__STATE__.calls.some((call) => call.cmd === "project_send")));
  await page.waitForSelector(`#rail-projects .rail-task[data-task-id]`);
  check("the new Task is listed in the workspace rail", await page.locator("#rail-projects .rail-task[data-task-id]").count() === 1);
  await page.keyboard.press("Escape");
  await page.evaluate(([id, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", { project: id, as: bot, text: "I created Task #1 and will report back." }), [projectId, botId]);
  await openProject(page, projectId);
  await page.waitForSelector("#workspace-view .task-chip");
  check("a Bot message naming a Task opens it from the Thread", await page.locator("#workspace-view .task-chip").count() === 1);
  await page.locator("#workspace-view .task-chip").first().click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-format6-dark.png" });
}, { viewport: { width: 1280, height: 820 } });

await runScenario("Project ask + Wake + runtime attention", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page); await createProject(page, "Operations");
  const projectId = await page.evaluate(() => window.__STATE__.projects[1].id);
  check("the rail lists every Project", await page.locator("#rail-projects button[data-project-id]").count() === 2);
  check("the new Project opens in the Thread", (await page.locator("#workspace-view").textContent()).includes("Operations"));
  check("sole-Bot Project resolves the composer recipient", (await page.locator("#workspace-view .recipient-chip").textContent()).includes("@pi"));
  await page.getByRole("button", { name: "Send a quiet note" }).click();
  check("quiet-note × clears the default recipient", (await page.locator("#workspace-view .project-recipient").textContent()).includes("Quiet note"));
  await page.evaluate(async (id) => {
    const bot = await window.__TAURI_INTERNALS__.invoke("bot_create", { name: "Reviewer", command: ["codex"] });
    await window.__TAURI_INTERNALS__.invoke("project_update", { project: id, addBots: [bot.id] });
  }, projectId);
  await openProject(page, projectId);
  const composer = page.locator("#workspace-view textarea[name='project_message']");
  await composer.fill("@rev"); await composer.press("ArrowDown"); await composer.press("Enter");
  await page.waitForFunction(() => document.querySelector("#workspace-view .recipient-chip")?.textContent.includes("@Reviewer"));
  check("multi-Bot composer resolves keyboard mention autocomplete", (await page.locator("#workspace-view .recipient-chip").textContent()).includes("@Reviewer"));
  await page.evaluate(() => window.__MOCK__.failNextSend());
  const message = page.locator("#workspace-view textarea[name='project_message']");
  await message.fill("Pending delivery");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForFunction(() => document.querySelector("#workspace-notice")?.textContent.includes("lost response after commit"));
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.filter((call) => call.cmd === "project_send" && call.args.text === "Pending delivery").length === 2);
  check("pending Project send retry reuses the unchanged idempotency key", await page.evaluate(() => { const calls = window.__STATE__.calls.filter((call) => call.cmd === "project_send" && call.args.text === "Pending delivery"); return calls.length === 2 && calls[0].args.idempotencyKey === calls[1].args.idempotencyKey; }));
  check("lost Project send commits one Record after retry", await page.evaluate((id) => window.__STATE__.projectRecords.get(`project:${id}`).filter((record) => record.content?.text === "Pending delivery").length, projectId) === 1);
  const askSeq = await page.evaluate((id) => window.__MOCK__.ask(id, "Deploy now or after review?", ["Now", "After review"]), projectId);
  await openProject(page, projectId);
  await page.waitForFunction(() => document.querySelector("#workspace-view")?.textContent.includes("Needs your answer"));
  check("open ask is named as Needs your answer", (await page.locator("#workspace-view").textContent()).includes("Needs your answer"));
  check("structured ask exposes numbered options", await page.locator("#workspace-view .ask-option").count() >= 2);
  await page.locator("#workspace-view .ask-option").first().click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "project_send" && call.args.replyTo));
  check("answering an ask replies by Record reference", await page.evaluate(([id, seq]) => window.__STATE__.calls.some((call) => call.cmd === "project_send" && call.args.project === id && call.args.replyTo === seq), [projectId, askSeq]));
  const wakeSeq = await page.evaluate((id) => window.__MOCK__.wake(id, "run smoke tests", "in 10m"), projectId);
  await openProject(page, projectId);
  await page.waitForFunction(() => document.querySelector("#workspace-view")?.textContent.includes("in 10m"));
  check("Project thread renders an open Wake with its schedule", (await page.locator("#workspace-view").textContent()).includes("in 10m"));
  await button(page, /Cancel/).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "wake_cancel"));
  check("Wake cancellation uses its Record reference", await page.evaluate(([id, seq]) => window.__STATE__.calls.some((call) => call.cmd === "wake_cancel" && call.args.project === id && call.args.wakeSeq === seq), [projectId, wakeSeq]));
  await page.evaluate(([id, botId]) => window.__MOCK__.attention(id, botId), [projectId, await page.evaluate(() => window.__STATE__.bots[0].id)]);
  await openProject(page, projectId);
  await page.waitForFunction(() => document.querySelector("#workspace-view")?.textContent.includes("Runtime attention"));
  check("attention is distinct from ask and Wake", (await page.locator("#workspace-view").textContent()).includes("Runtime attention"));
  await button(page, /Retry knock/).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "reset_knock"));
  check("attention retry targets the affected Bot session", await page.evaluate((id) => window.__STATE__.calls.some((call) => call.cmd === "reset_knock" && call.args.project === id && call.args.bot), projectId));
  check("ask and Wake Records retain dense sequence numbers", await page.evaluate(([id, a, w]) => window.__STATE__.projectRecords.get(`project:${id}`).some((record) => record.seq === a) && window.__STATE__.projectRecords.get(`project:${id}`).some((record) => record.seq === w), [projectId, askSeq, wakeSeq]));
}, { viewport: { width: 1280, height: 820 } });

await runScenario("Task Worker spawn -> stop -> attach -> raw diagnostic", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page);
  await createTask(page, "Compile artifact");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  const preview = page.getByRole("button", { name: /walkthrough\.html/ });
  check("Task Inspector exposes the HTML deliverable preview", await preview.count() === 1);
  await preview.click();
  await page.waitForSelector("iframe.preview-html-frame");
  check("HTML preview is sandboxed", await page.locator("iframe.preview-html-frame").getAttribute("sandbox") === "");
  const previewChip = page.locator(".preview-chip").filter({ hasText: "walkthrough.html" }).first();
  check("HTML preview chip exposes expanded state", await previewChip.getAttribute("aria-expanded") === "true");
  await previewChip.click();
  await page.waitForFunction(() => document.querySelector(".preview-chip")?.getAttribute("aria-expanded") === "false");
  check("deliverable preview collapses without leaving the Task", await page.locator(".preview-slot").first().isHidden());
  const workerButton = button(page, /Spawn worker/); check("Task view exposes Worker spawn", await workerButton.count() === 1); await workerButton.click();
  const prompt = field(page, "#side-peek textarea[name='worker_prompt']");
  await prompt.fill("Build and report the artifact");
  await button(page, /Spawn worker|Start worker/).click(); await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "worker_spawn"));
  const spawn = await page.evaluate(() => window.__STATE__.calls.find((call) => call.cmd === "worker_spawn"));
  check("Worker spawn carries task, prompt, and command", spawn.args.task === taskId && spawn.args.prompt && (spawn.args.command || spawn.args.agent));
  const workerId = await page.evaluate(() => window.__STATE__.workers[0].id);
  const activeAttach = button(page, /Open Worker terminal|Attach/);
  check("active Worker exposes terminal attach", await activeAttach.count() === 1);
  await activeAttach.click(); await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "attach_panel"));
  check("active Worker attach uses the worker target", await page.evaluate((id) => window.__STATE__.calls.some((call) => call.cmd === "attach_panel" && call.args.worker === id), workerId));
  await page.keyboard.press("Escape");
  check("first Escape closes the Worker terminal but preserves the Task peek", await page.locator("#drawer").isHidden() && await page.locator("#side-peek:not([hidden])").count() === 1);
  const stop = button(page, /Stop/); check("active Worker exposes Stop", await stop.count() === 1); await stop.click(); await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "worker_stop"));
  check("Stop writes worker_stop for the selected Worker", await page.evaluate((id) => window.__STATE__.calls.some((call) => call.cmd === "worker_stop" && call.args.worker === id), workerId));
  await page.evaluate((id) => window.__MOCK__.settleWorker(id, "empty"), workerId); await page.waitForTimeout(100);
  await openProject(page, await page.evaluate(() => window.__STATE__.projects[0].id));
  await page.locator(`#rail-projects .rail-task[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.waitForTimeout(100);
  check("settled Worker keeps a raw diagnostic disclosure", await page.locator("#side-peek").first().textContent().then((text) => /diagnostic|permission denied|raw/i.test(text)));
  check("settled Worker has no terminal attach action", await button(page, /Open Worker terminal|Attach/).count() === 0);
  await page.keyboard.press("Escape");
  check("second Escape closes the Task peek", await page.locator("#side-peek").isHidden());
}, { viewport: { width: 1280, height: 820 } });

await runScenario("mutation refusal survives the 3-second poll", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page); await createTask(page, "Slow flip");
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
  check("Escape in the title rename saves nothing", await page.evaluate(() => window.__STATE__.projects[0].title) === "New Project");
});

await runScenario("Bot avatar states, Worker attention, and Delivered disclosure", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page); await createTask(page, "Flagged job");
  await button(page, /Spawn worker/).click();
  await field(page, "#side-peek textarea[name='worker_prompt']").fill("Build and report the artifact");
  await button(page, /Start worker/).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "worker_spawn"));
  const workerId = await page.evaluate(() => window.__STATE__.workers[0].id);
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  const projectId = await page.evaluate(() => window.__STATE__.projects[0].id);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await page.evaluate(async (id) => {
    const extra = await window.__TAURI_INTERNALS__.invoke("bot_create", { name: "Extra", command: ["codex"] });
    await window.__TAURI_INTERNALS__.invoke("project_update", { project: id, addBots: [extra.id] });
  }, projectId);
  await openProject(page, projectId);
  for (const [observed, label] of [["working", "Working"], ["idle", "Ready"], ["blocked", "Needs you"], ["unknown", "Unknown"]]) {
    await page.evaluate(([id, b, s]) => window.__MOCK__.setPanel(`${id}:${b}`, s), [projectId, botId, observed]);
    await openProject(page, projectId);
    await page.waitForFunction(([id, text]) => document.querySelector(`#workspace-view .bot-avatar[data-bot-id="${id}"]`)?.getAttribute("aria-label")?.includes(text), [botId, label]);
    const labels = await page.locator("#workspace-view .bot-avatar").evaluateAll((nodes) => nodes.map((node) => node.getAttribute("aria-label")));
    check(`the Bot avatar names an observed ${observed} session as ${label}`, labels[0].includes(label) && labels[1].includes("Not running"));
  }
  await page.evaluate(([t, w]) => window.__MOCK__.addNeedsYou(t, { reason: "attention", worker: w, state: "unconfirmed" }), [taskId, workerId]);
  await openProject(page, projectId);
  await page.waitForFunction(() => document.querySelector("#side-peek .attention-banner")?.textContent.includes("Runtime attention"), null, { timeout: 6000 });
  const banner = await page.locator("#side-peek .attention-banner").first().textContent();
  check("Worker attention reads as a Needs-you banner naming the Worker", banner.includes("Runtime attention") && banner.includes(`Worker ${workerId}`));
  check("attended Worker row dot is amber", await page.locator(`#side-peek .worker-row[data-worker-id="${workerId}"] .status-dot.needs-you`).count() === 1);
  await page.evaluate((t) => window.__MOCK__.addNeedsYou(t, "ask"), taskId);
  await page.evaluate((t) => window.__MOCK__.addNeedsYou(t, "blocked"), taskId);
  await page.keyboard.press("Escape");
  await openBoard(page, projectId);
  await page.locator(`#rail-projects button[data-project-board="${projectId}"]`).click();
  await page.waitForFunction(() => document.querySelector("#workspace-view .task-board"));
  check("board badge names reasons in product language", (await page.locator("#workspace-view .needs-you-badge").first().textContent()) === "Runtime attention · Needs your answer · Blocked terminal");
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
  await openBoard(page, projectId);
  await page.getByRole("button", { name: "Delivered", exact: true }).click();
  await page.waitForSelector("#workspace-view details.task-group");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-board-dark.png" });
  const settled = page.locator("#workspace-view details.task-group");
  check("Delivered and Canceled are separate collapsed disclosures carrying counts", await settled.count() === 2
    && (await settled.nth(0).locator("summary").textContent()).trim() === "Delivered 6"
    && (await settled.nth(1).locator("summary").textContent()).trim() === "Canceled 2"
    && (await settled.nth(0).getAttribute("open")) === null && (await settled.nth(1).getAttribute("open")) === null);
  check("canceled Tasks sit only under the Canceled disclosure", await settled.nth(0).locator(".task-row-title", { hasText: "Withdrawn" }).count() === 0 && await settled.nth(1).locator(".task-row-title", { hasText: "Withdrawn" }).count() === 2);
  await settled.nth(0).locator("summary").click();
  check("opened Delivered disclosure shows at most five rows", await settled.nth(0).locator(".task-row").count() === 5);
  await settled.nth(0).getByRole("button", { name: "Show 1 more" }).click();
  check("Show N more reveals the remaining delivered rows", await settled.nth(0).locator(".task-row").count() === 6);
  check("Canceled disclosure stays collapsed alongside", (await settled.nth(1).getAttribute("open")) === null);
  // A poll re-render replaces the whole view; an opened disclosure must come back open.
  await page.evaluate(() => { document.querySelector("#workspace-view").firstElementChild.dataset.probe = "stale"; });
  await page.evaluate((id) => window.__TAURI_INTERNALS__.invoke("task_create", { project: id, title: "Poll churn" }), projectId);
  await page.waitForFunction(() => document.querySelector("#workspace-view").firstElementChild?.dataset.probe !== "stale", null, { timeout: 6000 });
  const reopened = page.locator("#workspace-view details.task-group").nth(0);
  check("an opened disclosure stays open across a poll re-render", await reopened.getAttribute("open") !== null && await reopened.locator(".task-row").count() === 6);
  check("a collapsed disclosure stays collapsed across a poll re-render", (await page.locator("#workspace-view details.task-group").nth(1).getAttribute("open")) === null);
});

await runScenario("narrow and reduced-motion terminal surface", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page);
  check("reduced motion is honored", await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches));
  const terminal = page.locator("#workspace-view .bot-avatar").first();
  check("Project exposes a Bot terminal trigger", await terminal.count() === 1);
  await terminal.click(); await page.waitForSelector("#drawer:not([hidden])");
  check("narrow terminal is an overlay", await page.evaluate(() => document.querySelector("#drawer")?.getBoundingClientRect().width > 0 && document.querySelector("#app")?.classList.contains("drawer-open")));
  check("terminal close remains keyboard reachable", await page.locator("#drawer-close, #drawer button[aria-label*='close' i]").count() === 1);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-format6-narrow-light.png" });
  await page.keyboard.press("Escape");
}, { viewport: { width: 640, height: 900 }, reducedMotion: true, colorScheme: "light" });

await runScenario("light work canvas", async (page) => {
  await openFirstRun(page); await createFirstBotProject(page); await createTask(page, "Review the launch checklist", "Deliverables, decisions, and Worker progress live in one Task card.");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-format6-light.png" });
}, { viewport: { width: 1280, height: 820 }, colorScheme: "light" });

server.close();
if (failures.length) { console.error(`\nFailed ${failures.length} scenario(s):\n${failures.join("\n")}`); process.exit(1); }
console.log("\nAll desktop Format-6 browser checks passed.");
