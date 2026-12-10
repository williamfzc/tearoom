// Format-6 desktop browser checks: decoupled Projects, lower-rail Bots Direct Chat,
// Bot Settings modal, Task Side Peek (Assignees, Decision card, Timeline, active Workers), and Split View terminal.
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { platform } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { browserOptions, loadChromium, startUiServer } from "./browser-support.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const UI = resolve(process.argv[2] || join(here, "..", "app", "dist"));
const chromium = await loadChromium("desktop-chat");
const browserLaunch = browserOptions(chromium);
const { server, baseUrl } = await startUiServer(UI);
const failures = [];
const seenScenarios = [];
let ranScenarios = 0;
const scenarioFilter = (process.env.TEAROOM_BROWSER_FILTER || "").trim().toLowerCase();
const mod = platform() === "darwin" ? "Meta" : "Control";

const check = (name, cond, detail = "") => { assert.ok(cond, `${name}${detail ? ` — ${detail}` : ""}`); console.log(`PASS ${name}`); };
const field = (page, ...sel) => page.locator(sel.join(", ")).first();
const button = (page, names) => page.getByRole("button", { name: names instanceof RegExp ? names : new RegExp(`^(?:${names.join("|")})$`, "i") }).first();

async function runScenario(name, body, options = {}) {
  seenScenarios.push(name);
  if (scenarioFilter && !name.toLowerCase().includes(scenarioFilter)) return;
  ranScenarios += 1;
  const browser = await chromium.launch({ ...browserLaunch, headless: true });
  const context = await browser.newContext({
    viewport: options.viewport || { width: 1280, height: 820 },
    colorScheme: options.colorScheme || "dark",
    reducedMotion: options.reducedMotion ? "reduce" : "no-preference",
  });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await context.tracing.start({ screenshots: true, snapshots: true });
  const errors = [];
  const debug = Boolean(process.env.TEAROOM_DEBUG);
  await context.addInitScript(() => {
    window.addEventListener("unhandledrejection", (e) => console.error("UNHANDLED", String(e.reason?.stack || e.reason)));
  });
  await context.addInitScript((uninstalledAgents) => {
    const state = {
      initialized: false, nextProject: 1, nextTask: 1, nextWorker: 1,
      bots: [], projects: [], tasks: [], workers: [], projectRecords: new Map(),
      taskRecords: new Map(), taskSessions: new Map(), files: new Map(), calls: [], panels: new Map(), idempotency: new Map(),
      failNextProjectSend: false, failNextUpload: false, uploads: new Map(), stall: null,
      serviceError: "", runtime: { serviceRunning: true, hcReachable: true, hcSocket: "/tmp/tearoom-hc.sock" },
      theme: (() => {
        try {
          const saved = sessionStorage.getItem("tearoom.mock.theme");
          if (saved) return JSON.parse(saved);
        } catch {}
        return { appearance: "system", theme: "celadon" };
      })(),
      workerPolicy: { defaultAgent: "pi", allowCustomCommand: false, agents: { pi: { allowed: true, model: null } } },
      // Mirrors app/src/remote/mod.rs RemoteState: one invite plus one session.
      // suppressConnected lets a test hold the renderer's status stale until cancel.
      remote: { origin: null, connected: false, suppressConnected: false },
    };
    const callbacks = new Map();
    let callbackSeq = 1;
    const now = () => new Date().toISOString();
    const records = (kind, id) => {
      const map = kind === "project" ? state.projectRecords : state.taskRecords;
      if (!map.has(`${kind}:${id}`)) map.set(`${kind}:${id}`, []);
      return map.get(`${kind}:${id}`);
    };
    const bot = (id) => state.bots.find((x) => x.id === id);
    const project = (id) => state.projects.find((x) => x.id === id);
    const task = (id) => state.tasks.find((x) => x.id === id);
    const projectTasks = (id) => state.tasks.filter((x) => x.projectId === id);
    const syncProject = (item) => {
      if (!item) return;
      const tasks = projectTasks(item.id);
      item.tasks = tasks;
      item.counts = {
        todo: tasks.filter((t) => t.status === "todo").length,
        inProgress: tasks.filter((t) => t.status === "in_progress").length,
        waiting: tasks.filter((t) => t.status === "waiting").length,
        delivered: tasks.filter((t) => t.status === "delivered").length,
        canceled: tasks.filter((t) => t.status === "canceled").length,
      };
      item.projectNeeds ||= [];
      item.needsYou = [...item.projectNeeds, ...tasks.flatMap((t) => t.needsYou || [])];
      item.counts.needsYou = item.needsYou.length;
      item.openAsks ||= [];
      item.openWakes ||= [];
    };
    const addRecord = (kind, id, author, content) => {
      const list = records(kind, id);
      const record = { scope_id: id, seq: list.length + 1, author, at: now(), content };
      list.push(record);
      return record;
    };
    // Mirror app/src/worker_commands.rs: core Worker verbatim (snake_case) plus
    // exactly the two injected camelCase panel fields, null for unknown panels.
    const workerWire = (worker) => {
      const panel = ["pending", "launching", "running"].includes(worker.state)
        ? state.panels.get(worker.panel)
        : undefined;
      return { ...worker, panelStatus: panel?.state ?? null, panelActivity: panel?.activity ?? null };
    };
    const addReason = (item, reason) => {
      const key = typeof reason === "string" ? reason : reason.reason;
      const target = item.projectId ? (item.needsYou ||= []) : (item.projectNeeds ||= []);
      if (!target.some((v) => (typeof v === "string" ? v : v.reason) === key && (v.seq == null || v.seq === reason.seq))) target.push(reason);
      syncProject(item.projectId ? project(item.projectId) : item);
    };
    const clearReason = (item, reason, seq = null) => {
      if (item.projectId) {
        item.needsYou = (item.needsYou || []).filter((v) => (typeof v === "string" ? v : v.reason) !== reason || (seq != null && v.seq !== seq));
        syncProject(project(item.projectId));
      } else {
        item.projectNeeds = (item.projectNeeds || []).filter((v) => (typeof v === "string" ? v : v.reason) !== reason);
        syncProject(item);
      }
    };
    const taskWorkers = (tid) => {
      const own = state.workers.filter((w) => w.task_id === tid);
      const active = own.filter((w) => ["pending", "launching", "running"].includes(w.state)).length;
      return {
        active,
        settled: own.length - active,
        pending: own.filter((w) => w.state === "pending").length,
        launching: own.filter((w) => w.state === "launching").length,
        running: own.filter((w) => w.state === "running").length,
      };
    };
    const snapshot = () => ({
      initialized: state.initialized, home: "/tmp/tearoom-format6",
      workspaceTags: [...new Set(state.tasks.flatMap((x) => x.tags))].sort(),
      bots: state.bots.map((b) => {
        const key = `${b.directProjectId}:${b.id}`;
        const panel = state.panels.get(key);
        const openAsks = project(b.directProjectId)?.openAsks || [];
        return { ...b, status: panel ? { state: panel.state } : null, openAskCount: openAsks.length, openAsks, activeCount: state.workers.filter((w) => w.caller_bot_id === b.id && w.state === "running").length };
      }),
      projects: state.projects.filter((p) => !p.directBotId).map((p) => { syncProject(p); return { ...p, tasks: projectTasks(p.id).map((t) => ({ ...t, workers: taskWorkers(t.id) })), bots: [...p.bots] }; }),
      runningWakes: state.projects.flatMap((p) => (p.openWakes || []).filter((w) => w.running).map((w) => ({
        projectId: p.id,
        projectTitle: p.directBotId ? (bot(p.directBotId)?.name || p.title) : p.title,
        botId: p.directBotId || null,
        taskId: w.task ?? null,
        seq: w.seq,
        occurrence: w.running.occurrence,
        name: w.running.name,
        text: w.text || "Scheduled wake",
        startedMs: w.running.startedMs,
        kind: w.worker ? "worker" : "command",
      }))),
      workerPolicy: state.workerPolicy, theme: state.theme, serviceError: state.serviceError || null,
    });
    const detailProject = (id) => {
      const item = project(id);
      syncProject(item);
      return {
        ...item, bots: [...item.bots],
        botSessions: item.bots.map((botId) => ({
          id: botId, bot: botId, name: bot(botId)?.name || botId, panel: `${id}:${botId}`,
          live: Boolean(state.panels.get(`${id}:${botId}`)?.live),
          status: state.panels.get(`${id}:${botId}`)?.state || null,
          attention: item.attention?.botId === botId ? "Knock retries exhausted" : "",
          unread: item.attention?.botId === botId ? 1 : 0, observed: true,
        })),
      };
    };
    const detailTask = (id) => {
      const item = task(id);
      const proj = project(item.projectId);
      const waitingWake = item.waiting_wake_seq != null
        ? (proj?.openWakes || []).find((w) => w.seq === item.waiting_wake_seq) ?? null
        : null;
      const sessionMap = state.taskSessions.get(id) || new Map();
      const orderedBotIds = [...item.assignees];
      for (const bid of sessionMap.keys()) if (!orderedBotIds.includes(bid)) orderedBotIds.push(bid);
      const botSessions = orderedBotIds.map((botId) => {
        const seeded = sessionMap.get(botId);
        const panelInfo = state.panels.get(`task:${id}:${botId}`);
        return {
          bot: botId,
          panel: seeded?.panel ?? `task:${id}:${botId}`,
          live: seeded?.live ?? Boolean(panelInfo?.live),
          status: seeded?.status ?? panelInfo?.state ?? null,
          activity: seeded?.activity ?? null,
          attention: seeded?.attention ?? "",
          unread: seeded?.unread ?? 0,
        };
      });
      return {
        ...item,
        waiting_wake_seq: item.waiting_wake_seq ?? null,
        waitingWake,
        botSessions,
        workers: state.workers.filter((x) => x.task_id === id).map(workerWire),
      };
    };

    window.__STATE__ = state;
    window.__MOCK__ = {
      ask(projectId, text, options = []) {
        const item = project(projectId);
        const rec = addRecord("project", projectId, item.bots[0], { text, mentions: ["owner"], ask: { options } });
        item.openAsks = [...(item.openAsks || []), { seq: rec.seq, author: item.bots[0], text, options }];
        addReason(item, { reason: "ask", bot: item.bots[0], seq: rec.seq, text });
        return rec.seq;
      },
      taskAsk(taskId, text, options = [], authorBot = null) {
        const item = task(taskId);
        const author = authorBot || item.assignees?.[0] || state.bots[0]?.id || "bot";
        const rec = addRecord("task", taskId, author, { text, mentions: ["owner"], ask: { options } });
        item.openAsks = [...(item.openAsks || []), { seq: rec.seq, author, text, options }];
        addReason(item, { reason: "ask", seq: rec.seq, text });
        return rec.seq;
      },
      wake(projectId, text = "Run nightly checks") {
        const item = project(projectId);
        const rec = addRecord("project", projectId, item.bots[0] || "owner", { wake: { text, schedule: { kind: "in", seconds: 600 }, status: "open" } });
        item.openWakes = [...(item.openWakes || []), { seq: rec.seq, text, schedule: { kind: "in", seconds: 600 }, status: "open" }];
        return rec.seq;
      },
      seedWake(projectId, overrides = {}) {
        const item = project(projectId);
        const rec = addRecord("project", projectId, overrides.author || item.bots[0] || "owner", {
          text: overrides.text || "Scheduled wake",
          wake: { text: overrides.text || "Scheduled wake" },
        });
        const entry = {
          seq: rec.seq,
          author: rec.author,
          text: overrides.text || "Scheduled wake",
          life: overrides.life || "routine",
          task: overrides.task ?? null,
          to: overrides.to || (item.bots.length ? [item.bots[0]] : []),
          schedule: overrides.schedule || { kind: "cron", cron: "0 9 * * *", tz: "UTC" },
          run: overrides.run ?? null,
          when: overrides.when ?? null,
          once: Boolean(overrides.once),
          worker: overrides.worker ?? null,
          paused: Boolean(overrides.paused),
          dormant: Boolean(overrides.dormant),
          nextRun: overrides.nextRun ?? new Date(Date.now() + 3600_000).toISOString(),
          running: overrides.running ?? null,
          lastOutcome: overrides.lastOutcome ?? null,
        };
        item.openWakes = [...(item.openWakes || []), entry];
        if (entry.task) {
          const t = task(entry.task);
          if (t) {
            t.waiting_wake_seq = rec.seq;
            t.status = "waiting";
            t.statusNote = entry.text;
            t.status_note = entry.text;
            syncProject(item);
          }
        }
        return entry;
      },
      setWakeRunning(projectId, seq, running) {
        const item = project(projectId);
        const w = (item?.openWakes || []).find((entry) => entry.seq === Number(seq));
        if (w) w.running = running;
      },
      setTaskSession(taskId, botId, session) {
        if (!state.taskSessions.has(taskId)) state.taskSessions.set(taskId, new Map());
        state.taskSessions.get(taskId).set(botId, { ...session });
      },
      attention(projectId, botId) {
        const item = project(projectId);
        item.attention = { botId, retries: 3, unread: 1 };
        addReason(item, { reason: "attention", bot: botId, text: "Knock retries exhausted" });
      },
      settleWorker(workerId, workerState = "empty", diagnosticTail = "permission denied\ncommand exited 1", reportText = "", durationMs = 726000) {
        const item = state.workers.find((x) => x.id === workerId);
        const end = Date.now();
        item.started_ms = end - durationMs;
        item.finished_ms = end;
        item.state = workerState;
        item.diagnostic_tail = diagnosticTail;
        item.exit_code ??= workerState === "failed" ? 1 : 0;
        if (reportText) {
          const rec = addRecord("task", item.task_id, workerId, { type: "worker_report", text: reportText });
          item.result_seq = rec.seq;
        }
        const done = {
          type: "worker_done", worker_id: workerId, ending: workerState,
          result_seq: item.result_seq, exit_code: item.exit_code,
          duration_ms: durationMs, text: reportText,
        };
        if (item.signal != null) done.signal = item.signal;
        // The real worker_done record carries the tail only when there is no report text.
        if (!reportText) done.diagnostic_tail = diagnosticTail;
        addRecord("task", item.task_id, "tearoom", done);
      },
      seedPendingWorker(taskId, prompt) {
        const id = `worker-${state.nextWorker++}`;
        const spawnRec = addRecord("task", taskId, "tearoom", {
          type: "worker_spawn", worker_id: id, command: ["pi"], cwd: task(taskId).filesDir, prompt,
        });
        const worker = {
          id, task_id: taskId, caller_project_id: null, caller_bot_id: null,
          command: ["pi"], cwd: task(taskId).filesDir, panel: id, hc_address: null,
          baseline_turn: null, state: "pending", stop_requested: false,
          prompt_seq: spawnRec.seq, result_seq: null, diagnostic_tail: null,
          exit_code: null, signal: null, error: "", created: now(),
          started_ms: null, finished_ms: null, cleaned_up: false,
        };
        state.workers.push(worker);
        return workerWire(worker);
      },
      // A phone session is live, but remote_status keeps reporting disconnected
      // until cancel reconciles it (the renderer's pre-cancel poll is stale).
      armConnectedRemote() { state.remote.connected = true; state.remote.suppressConnected = true; },
      setPanel(key, stateName, reason = "", live = true, activity = null) { state.panels.set(key, { state: stateName, reason, live, activity }); },
      addNeedsYou(taskId, reason) { addReason(task(taskId), reason); },
      noteTask(taskId, text, author = "owner", quiet = false) { addRecord("task", taskId, author, { text, quiet }); },
      stallNext(command, ms = 3500, message = "mutation refused") { state.stall = { command, ms, message }; },
      failNextSend() { state.failNextProjectSend = true; },
    };
    window.__TAURI_INTERNALS__ = {
      transformCallback(fn) { const id = callbackSeq++; callbacks.set(id, fn); return id; },
      async invoke(command, args = {}) {
        state.calls.push({ cmd: command, args });
        if (state.stall?.command === command) {
          const stall = state.stall; state.stall = null;
          await new Promise((r) => setTimeout(r, stall.ms));
          throw new Error(stall.message);
        }
        if (command === "available_agents") {
          const unavailable = new Set(uninstalledAgents);
          const fixture = (id, name, installed, configured, baseCommand = [id]) => {
            const isInstalled = installed && !unavailable.has(id);
            return {
              id, name, kind: "cli", installed: isInstalled, configured: configured && isInstalled,
              baseCommand, command: baseCommand,
            };
          };
          const installed = [
            fixture("pi", "Pi", true, true, ["pi"]),
            fixture("codex", "Codex", true, true, ["codex", "--no-daemon"]),
            ...Array.from({ length: 8 }, (_, i) => fixture(`installed-${i + 1}`, `Installed Agent ${i + 1}`, true, false)),
          ];
          const notInstalled = [
            ...Array.from({ length: 29 }, (_, i) => fixture(`unavailable-${i + 1}`, `Unavailable Agent ${i + 1}`, false, false)),
            fixture("late-agent", "Late Agent", false, false, ["late-agent", "--profile", "safe"]),
          ];
          return { agents: [...installed, ...notInstalled] };
        }
        if (command === "workspace_snapshot") return snapshot();
        if (command === "theme_update") {
          state.theme = {
            ...state.theme,
            ...(args.appearance ? { appearance: args.appearance } : {}),
            ...(args.theme ? { theme: args.theme } : {}),
          };
          try { sessionStorage.setItem("tearoom.mock.theme", JSON.stringify(state.theme)); } catch {}
          return state.theme;
        }
        if (command === "worker_policy_update") {
          state.workerPolicy = args.policy;
          return { policy: state.workerPolicy };
        }
        if (command === "bot_create") {
          state.initialized = true;
          const id = `${String(args.name).toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${state.bots.length + 1}`;
          const directProjectId = `direct-${id}`;
          const item = { id, name: args.name, command: args.command, directProjectId, home: `/tmp/tearoom-format6/bots/${id}`, purpose: String(args.soul || "").split("\n").find((l) => l.trim() && !l.startsWith("#")) || "Builds and verifies changes." };
          state.bots.push(item);
          state.projects.push({ id: directProjectId, number: 0, title: args.name, bots: [id], directBotId: id, tasks: [], counts: {}, needsYou: [], projectNeeds: [], openAsks: [], openWakes: [], attention: null });
          records("project", directProjectId);
          state.files.set(id, { "SOUL.md": args.soul || "# Bot\n\nBuilds.", "MEMORY.md": "# Memory\n", "AGENTS.md": "# Generated\n" });
          return item;
        }
        if (command === "bot_update") {
          const item = bot(args.bot);
          if (args.name) item.name = args.name;
          if (args.command) item.command = args.command;
          if (args.soul !== undefined) { const map = state.files.get(args.bot); if (map) map["SOUL.md"] = args.soul; }
          return item;
        }
        if (command === "bot_delete") { state.bots = state.bots.filter((b) => b.id !== args.bot); return { id: args.bot, deleted: true }; }
        if (command === "bot_files_list") { const map = state.files.get(args.bot) || {}; return { botId: args.bot, files: Object.keys(map).map((path) => ({ path, readonly: ["AGENTS.md", "CLAUDE.md"].includes(path) })) }; }
        if (command === "bot_file_read") { const map = state.files.get(args.bot) || {}; return { path: args.path, readonly: args.path === "AGENTS.md", content: map[args.path] || "" }; }
        if (command === "bot_file_write") { state.files.get(args.bot)[args.path] = args.content; return { saved: true }; }
        if (command === "project_create") {
          state.initialized = true;
          const id = `project-${state.nextProject++}`;
          const item = { id, number: state.nextProject - 1, title: args.title, bots: [...(args.bots || [])], tasks: [], counts: {}, needsYou: [], projectNeeds: [], openAsks: [], openWakes: [], attention: null };
          state.projects.push(item); records("project", id); syncProject(item); return item;
        }
        if (command === "project_update") {
          const item = project(args.project);
          if (args.title) item.title = args.title;
          return item;
        }
        if (command === "project_delete") { state.projects = state.projects.filter((p) => p.id !== args.project); return { id: args.project, deleted: true }; }
        if (command === "project_detail") return detailProject(args.project);
        if (command === "project_new_session" || (command === "project_restart" && args.newSession)) {
          const item = project(args.project);
          const rec = addRecord("project", item.id, "owner", {
            type: "session_reset", bot: args.bot, text: "Started a new session",
          });
          item.attention = null;
          item.projectNeeds = (item.projectNeeds || []).filter((reason) => reason?.reason !== "attention");
          syncProject(item);
          return { seq: rec.seq, acknowledged: 1, panel: `panel-${args.bot}` };
        }
        if (command === "project_restart") return { panel: `panel-${args.bot}`, status: "idle" };
        if (command === "runtime_status") return {
          running: state.runtime.serviceRunning, stopping: false,
          workspace: { root: "/tmp/tearoom-format6" },
          hc: { reachable: state.runtime.hcReachable, socket: state.runtime.hcSocket },
          last_error: state.serviceError || null,
        };
        if (command === "service_restart") { state.runtime.serviceRunning = true; return { restarted: true }; }
        if (command === "hc_restart") {
          if (args.confirm !== true) throw new Error("confirmation is required");
          state.runtime.hcReachable = true;
          return { restarted: true };
        }
        if (command === "project_records") return { records: records("project", args.project).filter((e) => e.seq > (args.after || 0)) };
        if (command === "project_send") {
          const item = project(args.project);
          const to = args.to || (args.quiet ? [] : item.bots.length === 1 ? [item.bots[0]] : []);
          const content = typeof args.json === "string" ? JSON.parse(args.json) : (args.json || { text: args.text, mentions: to, reply_to: args.replyTo, attachments: args.attachments });
          if (args.idempotencyKey && state.idempotency.has(args.idempotencyKey)) return state.idempotency.get(args.idempotencyKey);
          const rec = addRecord("project", item.id, args.as || "owner", content);
          if (content.wake?.cancel && args.replyTo != null) item.openWakes = (item.openWakes || []).filter((w) => w.seq !== Number(args.replyTo));
          else if (content.wake || content.type === "wake") item.openWakes = [...(item.openWakes || []), { seq: rec.seq, ...(content.wake || content) }];
          if (content.ask || content.type === "ask" || to.includes("owner")) { item.openAsks = [...(item.openAsks || []), { seq: rec.seq, text: content.text || args.text, options: content.ask?.options || [] }]; addReason(item, "ask"); }
          if (args.replyTo != null) { item.openAsks = (item.openAsks || []).filter((a) => a.seq !== Number(args.replyTo)); if (!item.openAsks.length) clearReason(item, "ask"); }
          if (args.idempotencyKey) state.idempotency.set(args.idempotencyKey, rec);
          if (state.failNextProjectSend) { state.failNextProjectSend = false; throw new Error("lost response after commit"); }
          return rec;
        }
        if (command === "wake_create") {
          const item = project(args.project);
          if (args.idempotencyKey && state.idempotency.has(args.idempotencyKey)) return state.idempotency.get(args.idempotencyKey);
          const schedule = args.cron
            ? { kind: "cron", cron: args.cron, tz: args.tz || undefined }
            : args.every
              ? { kind: "every", seconds: Number(args.every) }
              : args.inSecs
                ? { kind: "in", seconds: Number(args.inSecs) }
                : args.at
                  ? { kind: "at", at: args.at }
                  : { kind: "now" };
          const life = args.cron || (args.every && !args.once) ? "routine" : "wait";
          const rec = addRecord("project", item.id, "owner", { text: args.text, wake: { ...args, schedule } });
          const nextRun = args.inSecs
            ? new Date(Date.now() + Number(args.inSecs) * 1000).toISOString()
            : args.every
              ? new Date(Date.now() + Number(args.every) * 1000).toISOString()
              : args.cron
                ? new Date(Date.now() + 3600_000).toISOString()
                : null;
          const entry = {
            seq: rec.seq,
            author: "owner",
            text: args.text,
            life,
            task: args.task ?? null,
            to: args.to || [],
            schedule,
            run: args.run?.length ? { command: [...args.run], cwd: args.runCwd ?? null } : null,
            when: args.when ?? null,
            once: Boolean(args.once),
            worker: args.workerPrompt ? {
              command: [args.workerAgent || "pi", ...(args.workerModel ? ["--model", args.workerModel] : [])],
              prompt: args.workerPrompt,
              notify: args.notify || "on_failure",
            } : null,
            paused: false,
            dormant: false,
            nextRun,
            running: null,
            lastOutcome: null,
          };
          item.openWakes = [...(item.openWakes || []), entry];
          if (args.task) {
            const bound = task(args.task);
            if (bound) {
              bound.status = "waiting";
              bound.statusNote = args.text;
              bound.status_note = args.text;
              bound.waiting_wake_seq = rec.seq;
              bound.updated = now();
              syncProject(item);
            }
          }
          if (args.idempotencyKey) state.idempotency.set(args.idempotencyKey, rec);
          return rec;
        }
        if (command === "wake_show") {
          const item = project(args.project);
          return (item?.openWakes || []).find((w) => w.seq === Number(args.wakeSeq)) || null;
        }
        if (command === "wake_pause" || command === "wake_resume") {
          const item = project(args.project);
          const w = (item?.openWakes || []).find((entry) => entry.seq === Number(args.wakeSeq));
          if (w) w.paused = command === "wake_pause";
          return { seq: Number(args.wakeSeq), paused: Boolean(w?.paused) };
        }
        if (command === "wake_trigger") {
          const item = project(args.project);
          const w = (item?.openWakes || []).find((entry) => entry.seq === Number(args.wakeSeq));
          if (w) w.lastOutcome = { ending: "fired", at: now(), text: w.text };
          return { triggered: true, wakeSeq: Number(args.wakeSeq) };
        }
        if (command === "wake_cancel") {
          const item = project(args.project);
          const seq = Number(args.wakeSeq);
          const existing = (item?.openWakes || []).find((w) => w.seq === seq);
          item.openWakes = (item.openWakes || []).filter((w) => w.seq !== seq);
          if (existing?.task) {
            const bound = task(existing.task);
            if (bound && bound.waiting_wake_seq === seq) {
              bound.waiting_wake_seq = null;
              bound.status = "in_progress";
              bound.statusNote = "";
              bound.status_note = "";
              bound.updated = now();
              syncProject(item);
            }
          }
          return { canceled: true, wakeSeq: seq };
        }
        if (command === "task_create") {
          const id = `task-${state.nextTask++}`;
          const ts = now();
          const ws = args.workspace || null;
          const item = { id, number: state.nextTask - 1, projectId: args.project, project_id: args.project, title: args.title, description: args.description || "", workspace: ws, workspaceDir: ws || `/tmp/tearoom-format6/tasks/${id}`, workspaceBranch: ws && ws.includes("wt/") ? "wt/demo" : null, tags: args.tags || [], assignees: [...(args.assignBots || [])], openAsks: [], status: "todo", statusNote: "", status_note: "", needsYou: [], filesDir: `/tmp/tearoom-format6/tasks/${id}/files`, files: ["walkthrough.html"], created: ts, updated: ts };
          state.tasks.push(item); syncProject(project(args.project)); return item;
        }
        if (command === "task_detail") return detailTask(args.task);
        if (command === "task_records") return { records: records("task", args.task).filter((e) => e.seq > (args.after || 0)) };
        if (command === "task_update") {
          const item = task(args.task);
          Object.assign(item, { title: args.title || item.title, description: args.description ?? item.description, updated: now() });
          if (args.workspace !== undefined) {
            const ws = String(args.workspace).trim() || null;
            item.workspace = ws;
            item.workspaceDir = ws || `/tmp/tearoom-format6/tasks/${item.id}`;
            item.workspaceBranch = ws && ws.includes("wt/") ? "wt/demo" : null;
          }
          const assigned = (args.assignBots || []).filter((id) => !item.assignees.includes(id));
          for (const b of args.assignBots || []) if (!item.assignees.includes(b)) item.assignees.push(b);
          if (args.unassignBots?.length) item.assignees = item.assignees.filter((b) => !args.unassignBots.includes(b));
          if (args.handoff && args.assignBots?.length) {
            const record = addRecord("task", item.id, "owner", { type: "task_updated", assigned, handoff: args.assignBots, woke: args.assignBots });
            item.latestActivity = { kind: "task_updated", author: "owner", at: record.at, text: "" };
          }
          syncProject(project(item.projectId));
          return item;
        }
        if (command === "task_status") {
          const item = task(args.task);
          const from = item.status;
          item.status = args.set === "reopened" ? "in_progress" : args.set;
          item.statusNote = args.text || ""; item.status_note = item.statusNote; item.updated = now();
          addRecord("task", item.id, args.as || "owner", { type: "task_status", from, to: item.status, text: item.statusNote });
          syncProject(project(item.projectId));
          return item;
        }
        if (command === "task_note") {
          const item = task(args.task);
          const content = { text: args.text, mentions: args.to || [], reply_to: args.replyTo, attachments: args.attachments };
          const rec = addRecord("task", args.task, args.as || "owner", content);
          if (args.replyTo != null) {
            item.openAsks = (item.openAsks || []).filter((a) => a.seq !== Number(args.replyTo));
            clearReason(item, "ask", Number(args.replyTo));
          }
          return rec;
        }
        if (command === "task_delete") {
          const item = task(args.task);
          state.tasks = state.tasks.filter((x) => x.id !== args.task);
          if (item) syncProject(project(item.projectId));
          return { deleted: args.task };
        }
        if (command === "task_bot_new_session" || (command === "task_bot_restart" && args.newSession)) {
          const rec = addRecord("task", args.task, "owner", {
            type: "session_reset", bot: args.bot, text: "Started a new task session",
          });
          const sMap = state.taskSessions.get(args.task);
          if (sMap?.has(args.bot)) {
            const cur = sMap.get(args.bot);
            sMap.set(args.bot, { ...cur, live: false, status: null, attention: "", unread: 0 });
          }
          return { task: args.task, bot: args.bot, new_session: true, seq: rec.seq, acknowledged: 1, panel: `task:${args.task}:${args.bot}` };
        }
        if (command === "task_bot_restart") {
          const sMap = state.taskSessions.get(args.task);
          if (sMap?.has(args.bot)) {
            const cur = sMap.get(args.bot);
            sMap.set(args.bot, { ...cur, attention: "" });
          }
          return { task: args.task, bot: args.bot, panel: `task:${args.task}:${args.bot}`, restarted: true };
        }
        if (command === "worker_list") return { workers: state.workers.filter((x) => !args.task || x.task_id === args.task).map(workerWire) };
        if (command === "worker_spawn") {
          const item = task(args.task); if (item.status === "todo") item.status = "in_progress";
          item.updated = now();
          const id = `worker-${state.nextWorker++}`;
          const commandArg = args.command || [args.agent || "pi"];
          const spawnRec = addRecord("task", item.id, "tearoom", {
            type: "worker_spawn", worker_id: id, command: commandArg, cwd: args.cwd || item.filesDir, prompt: args.prompt,
          });
          const startedMs = Date.now() - 45000;
          const worker = {
            id, task_id: item.id, caller_project_id: null, caller_bot_id: null,
            command: commandArg, cwd: args.cwd || item.filesDir, panel: id, hc_address: null,
            baseline_turn: null, state: "running", stop_requested: false,
            prompt_seq: spawnRec.seq, result_seq: null, diagnostic_tail: null,
            exit_code: null, signal: null, error: "", created: now(),
            started_ms: startedMs, finished_ms: null, cleaned_up: false,
          };
          state.workers.push(worker); item.workers = state.workers.filter((x) => x.task_id === item.id);
          syncProject(project(item.projectId));
          // The spawn CLI returns the bare Worker; panel fields are injected only by worker_list.
          return worker;
        }
        if (command === "worker_stop") { const item = state.workers.find((x) => x.id === args.worker); item.state = "canceled"; return item; }
        if (command === "remote_status") {
          return { origin: state.remote.origin, connected: state.remote.connected && !state.remote.suppressConnected };
        }
        if (command === "remote_start") {
          state.remote.origin = args.origin || "http://127.0.0.1:7761";
          state.remote.connected = false;
          state.remote.suppressConnected = false;
          return {
            url: `${state.remote.origin}/pair?token=mock-invite`,
            qr: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/veUAAAAASUVORK5CYII=",
            expiresIn: 120,
          };
        }
        if (command === "remote_cancel") {
          // RemoteState::cancel drops a pending invite but returns early when a
          // session is already connected, so the session survives.
          state.remote.suppressConnected = false;
          return;
        }
        if (command === "remote_stop") {
          state.remote.connected = false;
          state.remote.suppressConnected = false;
          state.remote.origin = null;
          return;
        }
        if (command === "reset_knock") {
          const item = project(args.project);
          if (item) {
            item.attention = null;
            item.projectNeeds = (item.projectNeeds || []).filter((reason) => reason?.reason !== "attention");
            syncProject(item);
          }
          const p = [...state.panels.values()][0]; if (p) p.state = "ready"; return { ok: true };
        }
        if (command === "panel_info") {
          const key = args.worker ? `worker:${args.worker}`
            : args.wake ? `wake:${args.project}:${args.wake.seq}:${args.wake.occurrence}`
              : args.task ? `task:${args.task}:${args.bot}`
                : `${args.project}:${args.bot}`;
          const info = state.panels.get(key) || { panel: "demo", live: true, state: "ready" };
          return { panel: info.panel || "demo", live: info.live !== false, status: info.state || "ready", reason: info.reason || "", session: key };
        }
        if (command === "attach_panel") return { session: 1, panel: "tr-demo" };
        if (command === "project_attachment_upload" || command === "task_attachment_upload") {
          if (state.failNextUpload) { state.failNextUpload = false; throw new Error("Fixture upload failed"); }
          const file = `attachment-${state.uploads.size}-${args.name}`;
          state.uploads.set(file, args.data);
          return { file, name: args.name, mime: args.mime, size: atob(args.data).length, sha256: "fixture" };
        }
        if (state.uploads.has(args.file) && ["project_file_preview", "task_file_preview"].includes(command)) {
          return { kind: args.mime.startsWith("image/") ? "image" : "download", file: args.file, mime: args.mime,
            dataUrl: `data:${args.mime};base64,${state.uploads.get(args.file)}` };
        }
        if (command === "task_file_preview") return args.file?.endsWith(".html") ? { kind: "html", file: args.file, html: "<h2>Walkthrough</h2>" } : { kind: "unsupported", file: args.file };
        return {};
      },
    };
  }, options.uninstalledAgents || []);

  const page = await context.newPage();
  page.on("pageerror", (err) => errors.push(String(err)));
  page.on("console", (msg) => { if (debug && msg.type() === "error") console.log(`   console.error ${msg.text()}`); });
  try {
    await body(page);
    check(`${name}: zero page errors`, errors.length === 0, errors.join("; "));
    await context.tracing.stop().catch(() => {});
  } catch (err) {
    failures.push(`${name}: ${err.message}`); console.error(`FAIL ${name}: ${err.message}`);
    const artifactDir = join(here, "..", "target", "browser-tests");
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80) || "scenario";
    await mkdir(artifactDir, { recursive: true }).catch(() => {});
    await page.screenshot({ path: join(artifactDir, `${slug}.png`), fullPage: true }).catch(() => {});
    await context.tracing.stop({ path: join(artifactDir, `${slug}.zip`) }).catch(() => {});
    if (debug) console.log("   visible:", (await page.locator("body").innerText().catch(() => "")).slice(0, 800));
  } finally { await browser.close(); }
}

async function openWorkspace(page) {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#app:not([hidden])");
  await page.waitForSelector("#workspace-view:not([hidden])");
}

async function createZeroBotProject(page, title = "Alpha Project") {
  await page.locator("#add-project-btn").click();
  await page.waitForSelector("#project-composer");
  await field(page, "#project-composer input[name='title']").fill(title);
  await button(page, /Create Project/).click();
  await page.waitForFunction((t) => document.querySelector("#workspace-view h1.room-title")?.textContent === t, title);
}

async function createBotViaRail(page, model = "GLM-5.3") {
  await page.locator("#add-bot-btn").click();
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");
  await page.waitForFunction(() => document.querySelector("#modal-host textarea[name='launch_command']")?.value === "pi");
  if (model) await field(page, "#modal-host textarea[name='launch_command']").fill(`pi --model ${model}`);
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#workspace-view .bot-direct-page");
}

async function createTask(page, title, description = "") {
  await page.locator('#workspace-view .f6-head').getByRole("button", { name: "+ New task", exact: true }).click();
  await page.waitForSelector("#task-composer");
  await field(page, "#task-composer input[name='title']").fill(title);
  if (description) await field(page, "#task-composer textarea[name='description']").fill(description);
  await page.getByRole("button", { name: "Create Task", exact: true }).click();
  await page.waitForSelector("#side-peek:not([hidden])");
}

await runScenario("decoupled Projects + lower-rail Bots Direct Chat + Settings modal", async (page) => {
  await openWorkspace(page);
  check("fresh home offers both New Project and New Bot without forcing Bot first",
    (await page.locator(".home-empty").textContent()).includes("New Project")
    && (await page.locator(".home-empty").textContent()).includes("New Bot"));

  await createZeroBotProject(page, "Alpha");
  check("Project opens pure Task board without Chat tab or Bot header pills",
    await page.locator("#workspace-view .view-switch").count() === 0
    && await page.locator("#workspace-view .bot-trigger").count() === 0
    && await page.locator("#workspace-view .task-board").count() === 1);

  await createBotViaRail(page, "GLM-5.3");
  check("creating a Bot opens its Direct Chat with model badge and puts it in lower rail",
    (await page.locator("#workspace-view .bot-model-badge").textContent()).includes("Pi · GLM-5.3")
    && (await page.locator("#rail-bots .rail-bot-item").getAttribute("title")).includes("GLM-5.3")
    && (await page.locator("#workspace-view").textContent()).includes("Settings"));

  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Settings", exact: true }).click();
  await page.waitForSelector("#modal-host:not([hidden]) .bot-settings-modal");
  check("Bot Settings modal omits Project membership list",
    (await page.locator("#modal-host .bot-projects-list").count()) === 0);
  await field(page, "#modal-host textarea[name='launch_command']").fill("pi --model GLM-5.3-Flash --thinking high");
  await field(page, "#modal-host textarea[name='bot_soul']").fill("Lead orchestrator.");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForFunction(() => document.querySelector("#workspace-view .bot-model-badge")?.textContent.includes("GLM-5.3-Flash"));
  check("Bot Settings modal updates launch command and SOUL.md cleanly",
    await page.evaluate(() => {
      const bot = window.__STATE__.bots[0];
      const idx = bot.command.indexOf("--thinking");
      return idx !== -1 && bot.command[idx + 1] === "high"
        && window.__STATE__.files.get(bot.id)["SOUL.md"].includes("Lead orchestrator");
    }));
  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Settings", exact: true }).click();
  await page.waitForSelector("#modal-host:not([hidden]) .bot-settings-modal");
  check("Bot Settings modal restores saved launch command",
    (await page.locator("#modal-host textarea[name='launch_command']").inputValue()) === "pi --model GLM-5.3-Flash --thinking high");
  await page.getByRole("button", { name: "Close settings" }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });

  // Follow a cross-project inline reference from Bot Direct Chat into the Side Peek.
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const taskId = await page.evaluate(async (pid) => (await window.__TAURI_INTERNALS__.invoke("task_create", { project: pid, title: "Ship decoupled UI", description: "Match design plates" })).id, projectId);
  await page.evaluate(([did, b]) => window.__TAURI_INTERNALS__.invoke("project_send", { project: did, as: b, text: "Working on **#1** now. PR #1, **PR** #1, commit #1, step #1, line #1, `#1`, ``show #1``, and #999 stay plain.\n\n```text\n#1\n```\n~~~text\n#1\n~~~" }), [directId, botId]);
  await page.evaluate(async (tid) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const old = await invoke("worker_spawn", { task: tid, agent: "pi", prompt: "Earlier attempt" });
    old.exit_code = 1; old.signal = 9;
    window.__MOCK__.settleWorker(old.id, "failed", "Earlier error");
  }, taskId);
  await page.locator(`#rail-bots .rail-bot-item[data-bot-id="${botId}"]`).click();
  const message = page.locator(".record-text").filter({ hasText: "Working on" });
  await message.waitFor();
  check("only the known Task reference is clickable inside the chat text",
    await message.locator("strong .task-link").count() === 1
    && await message.locator(".task-link").count() === 1
    && await page.locator(".record-tasks").count() === 0
    && (await message.locator(".task-link").getAttribute("title")) === "#1 Ship decoupled UI · In progress");
  await page.waitForSelector(`#workspace-view .task-link[data-task-id="${taskId}"]`);
  await page.locator(`#workspace-view .task-link[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("clicking an inline Task link inside Bot Direct Chat opens Task Side Peek cleanly",
    (await page.locator("#side-peek .peek-title").textContent()).includes("Ship decoupled UI"));
  check("settled-only Task shows no Worker control above Goal or tabs",
    await page.locator("#side-peek .active-workers").count() === 0
    && await page.locator("#side-peek .workers-toggle-pill, #side-peek .workers-drawer").count() === 0);
  await page.getByRole("tab", { name: /^Workers/ }).click();
  const failedRun = page.locator("#side-peek .worker-run-item").filter({ hasText: "pi run failed" });
  await failedRun.waitFor();
  check("failed Worker history is one concise summary with diagnostics collapsed",
    (await failedRun.locator(".timeline-run-summary").textContent()).includes("12m 6s")
    && (await failedRun.locator(".timeline-run-summary").textContent()).includes("Earlier error")
    && await failedRun.locator("details.diagnostic").getAttribute("open") === null
    && !(await failedRun.locator("pre").isVisible()));
  await failedRun.locator("> summary").click();
  await failedRun.locator("details.diagnostic summary").click();
  check("collapsed Worker diagnostics retain exit, signal, and raw tail",
    await failedRun.locator("pre").isVisible()
    && (await failedRun.locator("pre").textContent()).includes("exit_code: 1")
    && (await failedRun.locator("pre").textContent()).includes("signal: 9")
    && (await failedRun.locator("pre").textContent()).includes("Earlier error"));
  await failedRun.locator("details.diagnostic summary").click();

  await page.evaluate((tid) => window.__TAURI_INTERNALS__.invoke("worker_spawn", {
    task: tid, agent: "pi", prompt: "Verify the current change",
  }), taskId);
  const activeBar = page.locator("#side-peek .worker-list .active-worker-row");
  await activeBar.waitFor();
  await activeBar.locator(".worker-duration").waitFor();
  check("active Worker lives in Workers tab with elapsed, terminal, and Stop",
    await page.locator("#side-peek .active-workers").count() === 0
    && await page.getByRole("tab", { name: /^Workers/ }).locator(".tab-live-dot").isVisible()
    && (await activeBar.textContent()).includes("pi")
    && (await activeBar.textContent()).includes("Verify the current change")
    && /\d+s/.test(await activeBar.locator(".worker-duration").textContent())
    && await activeBar.getByRole("button", { name: "Open Worker terminal" }).isVisible()
    && await activeBar.getByRole("button", { name: "Stop", exact: true }).isVisible()
    && await page.locator("#side-peek .timeline-live").count() === 0
    && await page.locator("#side-peek .workers-drawer").count() === 0);
  const wireRow = await page.evaluate(async (tid) => {
    const res = await window.__TAURI_INTERNALS__.invoke("worker_list", { task: tid });
    return res.workers.find((w) => w.state === "running");
  }, taskId);
  check("worker_list rows use the snake_case core wire with prompt_seq and injected null panels",
    wireRow && !("prompt" in wireRow)
    && typeof wireRow.prompt_seq === "number"
    && typeof wireRow.started_ms === "number"
    && wireRow.panelStatus === null && wireRow.panelActivity === null);
  const pendingWorker = await page.evaluate((tid) =>
    window.__MOCK__.seedPendingWorker(tid, "Cold queued prompt first line\nsecond line"), taskId);
  const pendingId = pendingWorker.id;
  const pendingRow = page.locator(`#side-peek .active-worker-row[data-worker-id="${pendingId}"]`);
  await pendingRow.waitFor();
  check("cold pending Worker renders its prompt from the spawn Record without a start time",
    (await pendingRow.textContent()).includes("Cold queued prompt first line")
    && (await pendingRow.locator(".worker-duration").count()) === 0);
  await page.evaluate((panelKey) => window.__MOCK__.setPanel(panelKey, "working", "", true, "Read wakes.rs"), wireRow.panel);
  await activeBar.first().locator(".active-worker-activity").waitFor();
  check("active Worker keeps static goal on line 1 and live panelActivity on line 2 with seq anchor",
    (await activeBar.first().locator(".active-worker-goal").textContent()).includes("Verify the current change")
    && (await activeBar.first().locator(".active-worker-activity").textContent()) === "Read wakes.rs"
    && /^e\d+$/.test((await activeBar.first().locator(".worker-meta-seq").textContent()) || ""));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-bot-chat-dark.png" });
  const questionSeq = await page.evaluate(async ([id, bot]) => {
    const seq = window.__MOCK__.ask(id, "Which task should we ship first?");
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const send = (text, attachments) => invoke("project_send", { project: id, as: bot, text, attachments });
    await send("## Plan\n\nEarlier coordination note");
    const attachment = await invoke("project_attachment_upload", {
      project: id, name: "plan.png", mime: "image/png",
      data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/veUAAAAASUVORK5CYII=",
    });
    await send("## Plan update\n\nArchived coordination note for #1. " + "More details. ".repeat(60), [attachment]);
    await send("## Planned work\n\nA normal message");
    return seq;
  }, [directId, botId]);
  const askBadge = page.locator("#rail-bots .rail-bot-ask");
  await askBadge.waitFor();
  check("Bot rail names unanswered Direct Chat questions", (await askBadge.textContent()).includes("Needs your answer (1)"));
  const pending = page.getByRole("region", { name: "Needs your answer" });
  await pending.waitFor();
  const chat = page.locator(".thread-records");
  await chat.getByText("A normal message", { exact: true }).waitFor();
  const archived = chat.locator(".record-card").filter({ hasText: "Archived coordination note" });
  check("old plan text and Task links remain readable in the chat",
    await pending.getByText("Which task should we ship first?").isVisible()
    && await chat.getByText("Earlier coordination note", { exact: true }).isVisible()
    && await archived.getByRole("button", { name: "#1", exact: true }).isVisible());
  await page.locator('#side-peek [aria-label="Close Task"]').click();
  await page.waitForSelector("#side-peek", { state: "hidden" });
  const botMenu = page.getByRole("button", { name: "Bot menu" });
  await botMenu.click();
  const menu = page.getByRole("menu");
  check("the Bot menu offers terminal and new-session actions only",
    await menu.getByRole("menuitem", { name: "Open terminal" }).isVisible()
    && await menu.getByRole("menuitem", { name: "New session" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Restart Bot session" }).count() === 0
    && await menu.getByRole("menuitem", { name: "Retry / reset delivery" }).count() === 0
    && await menu.getByRole("menuitem", { name: "View latest plan" }).count() === 0);
  await page.keyboard.press("Escape");
  await archived.getByRole("button", { name: "plan.png", exact: true }).click();
  await page.getByRole("img", { name: "plan.png", exact: true }).waitFor();
  check("old plan attachments still open from the chat",
    await page.evaluate((id) => window.__STATE__.calls.some(({ cmd, args }) =>
      cmd === "project_file_preview" && args.project === id && args.file.endsWith("plan.png")), directId));
  await page.locator(".preview-lightbox").getByRole("button", { name: "Close", exact: true }).click();
  await message.getByRole("button", { name: "#1", exact: true }).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("active Worker stays in the single top bar while the owner handles a Decision",
    await page.locator("#side-peek .active-worker-row").filter({ hasText: "Verify the current change" }).isVisible()
    && await page.locator("#side-peek .timeline-live, #side-peek .workers-drawer").count() === 0);
  await page.locator('#side-peek [aria-label="Close Task"]').click();
  await page.waitForSelector("#side-peek", { state: "hidden" });
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-question-focus.png" });
  await pending.getByRole("button", { name: "Reply", exact: true }).click();
  const reply = page.getByRole("textbox", { name: "Direct message" });
  check("reply from the visible question focuses the composer", await reply.evaluate((input) => input === document.activeElement));
  await reply.fill("Ship the first task.");
  await reply.press("Enter");
  await pending.waitFor({ state: "detached" });
  check("reply is addressed to the asking Bot with the exact question reference",
    await page.evaluate(([seq, bot]) => window.__STATE__.calls.some(({ cmd, args }) =>
      cmd === "project_send" && args.replyTo === seq && args.to?.[0] === bot), [questionSeq, botId]));
  const answered = page.locator(".record-card").filter({ hasText: "Ship the first task." });
  await answered.getByRole("button", { name: "View original" }).click();
  const original = page.locator(`.record-card[data-seq="${questionSeq}"]`);
  check("Direct Chat links the answer back to the original question",
    await original.evaluate((node) => node.classList.contains("is-reply-target")));
  await original.getByRole("button", { name: "Reply", exact: true }).click();
  check("ordinary replies show who and what will receive the reply", await page.getByText("Replying to @pi", { exact: true }).isVisible());
  await page.getByRole("button", { name: "Cancel reply" }).click();
  check("reply context can be cleared before sending", await page.locator(".reply-target").count() === 0);
  await page.evaluate(() => { window.__STATE__.failNextUpload = true; });
  await page.locator(".project-composer input[type=file]").setInputFiles({
    name: "diagram.png", mimeType: "image/png",
    buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/veUAAAAASUVORK5CYII=", "base64"),
  });
  const projectSend = page.locator(".project-composer").getByRole("button", { name: "Send", exact: true });
  const retryUpload = page.locator(".project-composer").getByRole("button", { name: "Retry" });
  await retryUpload.waitFor();
  check("a failed upload stays in the draft and offers retry", await projectSend.isDisabled());
  await retryUpload.click();
  await projectSend.click();
  await page.getByRole("button", { name: "diagram.png", exact: true }).click();
  await page.getByRole("img", { name: "diagram.png" }).waitFor();
  await page.keyboard.press("Escape");
  await page.waitForSelector(".preview-lightbox", { state: "detached" });
  check("Escape closes the image lightbox without leaving the conversation",
    await page.locator("#workspace-view .bot-direct-page").isVisible());
  await page.getByRole("button", { name: "diagram.png", exact: true }).click();
  await page.getByRole("img", { name: "diagram.png" }).waitFor();
  check("Direct Chat can send and open an image without a caption", true);
  await page.locator(".preview-lightbox").getByRole("button", { name: "Close" }).click();
  await reply.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["image bytes"], "pasted.png", { type: "image/png" }));
    transfer.setData("text/plain", "pasted.png");
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: transfer }));
  });
  await page.locator(".attachment-thumb-img[src^='data:image/png;base64,']").waitFor();
  await page.getByRole("button", { name: "Preview pasted.png" }).click();
  await page.locator(".preview-lightbox").getByRole("img", { name: "pasted.png" }).waitFor();
  await page.keyboard.press("Escape");
  await page.waitForSelector(".preview-lightbox", { state: "detached" });
  check("Finder-style image paste shows data-URL thumbnail and opens lightbox",
    (await reply.textContent()).trim() === "");
  await page.getByRole("button", { name: "Remove pasted.png" }).click();
  check("pasted images can be removed before sending", await projectSend.isDisabled());
  await reply.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["shot bytes"], "", { type: "image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: transfer }));
  });
  await page.getByRole("button", { name: "Remove pasted-image.png" }).waitFor();
  await page.getByRole("button", { name: "Remove pasted-image.png" }).click();
  check("unnamed screenshot paste receives a generated filename", await projectSend.isDisabled());
  await reply.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["table image"], "table.png", { type: "image/png" }));
    transfer.setData("text/plain", "hello table");
    transfer.setData("text/html", "<table><tr><td>hello</td></tr></table>");
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: transfer }));
  });
  const richCount = await page.locator(".attachment-chip").count();
  const richText = (await reply.textContent()) || "";
  check("rich-text paste does not hijack fallback bitmap as attachment",
    richCount === 0 && richText.includes("hello"),
    `count=${richCount} text=${JSON.stringify(richText)}`);
  await reply.fill("");
  await reply.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["hello note"], "notes.txt", { type: "text/plain" }));
    transfer.setData("text/plain", "notes.txt");
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: transfer }));
  });
  await page.getByRole("button", { name: "Remove notes.txt" }).waitFor();
  check("copied non-image file pastes as a draft attachment",
    (await page.locator(".attachment-chip .attachment-name").textContent()) === "notes.txt"
    && (await reply.textContent()).trim() === "");
  await page.getByRole("button", { name: "Remove notes.txt" }).click();
  await reply.fill("请确认@p");
  await reply.press("ArrowDown");
  await reply.press("Enter");
  await reply.press("Enter");
  await page.waitForFunction((bot) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "project_send" && args.text === "请确认@pi" && args.to?.includes(bot)), botId);
  check("keyboard mention selection in Direct Chat addresses the Bot", true);
  await page.evaluate(async ([direct, project, task, bot]) => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    await invoke("task_create", { project, title: "Follow-up task" });
    window.__MOCK__.noteTask(task, "接着看#2。", bot, true);
    for (let index = 1; index <= 55; index += 1) {
      await invoke("project_send", { project: direct, as: bot, text: index === 1 ? "#2 · Timeline example 1" : `Timeline example ${index}` });
      window.__MOCK__.noteTask(task, `Activity example ${index}`, bot, true);
    }
    window.__MOCK__.noteTask(task, "Start the **#2** follow-up.\n\n" + "Context for the follow-up. ".repeat(22), bot, true);
  }, [directId, projectId, taskId, botId]);
  await message.getByRole("button", { name: "#1", exact: true }).click();
  const peek = page.locator("#side-peek");
  await peek.waitFor();
  await peek.getByRole("tab", { name: "Activity" }).click();
  const lastComment = peek.locator(".timeline-message").filter({ hasText: "Start the" });
  await lastComment.getByText("Show details", { exact: true }).click();
  const activity = peek.locator(".peek-scroll");
  check("a long Task activity scrolls while its composer stays visible",
    await activity.evaluate((node) => node.scrollHeight > node.clientHeight && node.scrollTop > 0)
    && await peek.getByRole("textbox", { name: "Task comment" }).evaluate((node) => {
      const { top, bottom } = node.getBoundingClientRect();
      return top >= 0 && bottom <= window.innerHeight;
    }));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-long-task-activity.png" });
  await lastComment.getByRole("button", { name: "#2", exact: true }).click();
  await peek.getByRole("heading", { name: "Follow-up task" }).waitFor();
  await peek.getByRole("button", { name: "Close Task" }).click();
  await message.getByRole("button", { name: "#1", exact: true }).click();
  await peek.getByRole("heading", { name: "Ship decoupled UI" }).waitFor();
  await peek.locator(".timeline-body").filter({ hasText: "接着看" }).getByRole("button", { name: "#2", exact: true }).click();
  await peek.getByRole("heading", { name: "Follow-up task" }).waitFor();
  await peek.getByRole("button", { name: "Close Task" }).click();

  const jump = page.getByRole("navigation", { name: "Conversation turns" });
  const dots = jump.locator(".minimap-dots");
  const firstTurn = jump.getByRole("button").first();
  const lastTurn = jump.getByRole("button").last();
  await chat.getByText("Timeline example 55", { exact: true }).waitFor();
  check("long conversations use nine spaced navigation dots",
    await chat.evaluate((node) => node.scrollHeight > node.clientHeight)
    && await jump.getByRole("button").count() === 9
    && await dots.evaluate((node) => node.scrollHeight === node.clientHeight));
  const rail = await dots.boundingBox();
  await page.mouse.move(rail.x + rail.width / 2, rail.y + rail.height / 2);
  await page.mouse.down();
  await page.mouse.move(rail.x + rail.width / 2, rail.y + rail.height - 1, { steps: 10 });
  await page.mouse.up();
  await page.waitForFunction(() => document.querySelector(".minimap-dot:last-child")?.getAttribute("aria-current") === "location");
  check("dragging the dot rail reaches the end without a scrollbar", true);
  await page.mouse.move(rail.x + rail.width / 2, rail.y + rail.height / 2);
  await page.mouse.down();
  await page.mouse.move(rail.x + rail.width / 2, rail.y + 1, { steps: 10 });
  await page.mouse.up();
  await page.waitForFunction(() => document.querySelector(".minimap-dot:first-child")?.getAttribute("aria-current") === "location");
  check("dragging back up reaches the beginning", await firstTurn.isVisible());
  await lastTurn.hover();
  await jump.getByRole("tooltip").getByText("Timeline example 55").waitFor();
  await lastTurn.click();
  await page.waitForFunction(() => {
    const node = document.querySelector(".thread-records");
    return node.scrollTop + node.clientHeight >= node.scrollHeight - 2;
  });
  check("the last turn can be reached from the scrollable navigator",
    (await lastTurn.getAttribute("aria-current")) === "location"
    && await reply.isVisible());
  const thumb = (node) => getComputedStyle(node).scrollbarColor;
  await chat.hover();
  const hoveredThumb = await chat.evaluate(thumb);
  await page.mouse.move(30, 25);
  check("the transcript scrollbar is visible only while interacting with the transcript",
    hoveredThumb !== await chat.evaluate(thumb) && (await chat.evaluate(thumb)).startsWith("rgba(0, 0, 0, 0)"));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-long-timeline.png" });
  await archived.getByRole("button", { name: "#1", exact: true }).click();
  await peek.getByRole("heading", { name: "Ship decoupled UI" }).waitFor();
  await page.setViewportSize({ width: 1440, height: 820 });
  await peek.getByRole("tab", { name: /^Files/ }).click();
  await peek.getByRole("button", { name: /walkthrough\.html/ }).click();
  const preview = page.locator("#file-drawer iframe");
  await preview.waitFor();
  await chat.getByRole("button", { name: "#2", exact: true }).click();
  await peek.getByRole("heading", { name: "Follow-up task" }).waitFor();
  check("a Task link replaces a preview from the previous Task", !await preview.isVisible());

});

await runScenario("Task assignees + Decision card + Unified Timeline + Comment composer", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("bot_create", { name: "reviewer", command: ["codex", "--no-daemon", "--model", "gpt-6.2-sol"] }));
  await createZeroBotProject(page, "Harness Core");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);

  await createTask(page, "WAL crash-recovery soak test", "Run 500 concurrent appends and verify 0 drift.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  const revId = await page.evaluate(() => window.__STATE__.bots[1].id);
  const piId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "Close Task");
  check("Task Side Peek owns its Project title and focuses Close Task",
    (await page.locator("#side-peek .peek-project").textContent()) === "Harness Core"
    && (await page.locator("#side-peek .peek-title").textContent()) === "WAL crash-recovery soak test"
    && await page.evaluate(() => document.activeElement?.getAttribute("aria-label") === "Close Task"));

  // Assign both Bots via inline '+' popover
  await page.locator("#side-peek .assignee-picker > summary").click();
  await page.locator("#side-peek .assignee-menu").getByRole("button", { name: "Assign @pi", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 1);
  await page.locator("#side-peek .assignee-picker > summary").click();
  check("Task assignee menu items stack vertically", await page.evaluate(() => {
    const items = [...document.querySelectorAll("#side-peek .assignee-menu .menu-item")].map((node) => node.getBoundingClientRect());
    return items.length >= 2 && items[1].top >= items[0].bottom - 1;
  }));
  await page.locator("#side-peek .assignee-menu").getByRole("button", { name: "Hand off to @reviewer" }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 2);
  check("A handoff queues one named Bot while ordinary assignment keeps ownership only",
    await page.locator("#side-peek").getByText("→ Handoff queued for @reviewer", { exact: true }).count() === 1
    && await page.evaluate(() => window.__STATE__.calls.filter((c) => c.cmd === "task_update" && c.args.assignBots).map((c) => Boolean(c.args.handoff)).join(",") === "false,true"));
  check("Task meta strip adds Assignee pills and updates Comment wake hint",
    (await page.locator("#side-peek .task-comment-hint").textContent()).includes("@pi, @reviewer"));
  await page.locator("#side-peek .assignee-picker > summary").click();
  await page.locator("#side-peek .assignee-menu").getByRole("button", { name: "Hand off to @pi" }).click();
  await page.getByText(/handed off to @pi/).waitFor();
  check("An existing assignee can receive another explicit handoff",
    await page.locator("#side-peek .assignee-pill").count() === 2
    && await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "task_update" && c.args.handoff && c.args.assignBots?.[0] === window.__STATE__.bots[0].id)));
  await page.waitForFunction((id) => {
    const records = window.__STATE__.taskRecords.get(`task:${id}`);
    const at = records?.at(-1)?.at;
    return at && document.querySelector(`.task-row[data-task-id="${id}"] .task-row-relative`)?.dataset.relativeTime === at;
  }, taskId);
  check("Task list time follows the latest activity record", true);
  const filter = page.getByRole("searchbox", { name: "Filter Tasks" });
  await filter.focus();
  // Advance the clock without changing the rendered node or the Record.
  const now = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(new Date(now + 120000));
  await page.waitForFunction((id) => document.querySelector(`.task-row[data-task-id="${id}"] .task-row-relative`)?.textContent === "2m", taskId);
  check("Task list relative time advances without a board refresh", true);
  await page.clock.setFixedTime(new Date());
  await filter.blur();

  // Seed a Task-scoped Decision + Worker run + status change, then answer Decision card.
  const askSeq = await page.evaluate(async ([tid, pId]) => {
    const w = await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: tid, agent: "codex", prompt: "Verify WAL crash recovery" });
    window.__MOCK__.settleWorker(w.id, "done", "", "Verified 500 appends cleanly.");
    await window.__TAURI_INTERNALS__.invoke("task_status", { task: tid, set: "waiting", text: "Waiting on release decision" });
    return window.__MOCK__.taskAsk(tid, "Approve merging PR #159 now?", ["Merge & Release", "Wait"], pId);
  }, [taskId, piId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector(`#workspace-view .task-row[data-task-id="${taskId}"]`);
  check("Project header shows compact done/total completion counter",
    (await page.locator("#workspace-view .project-progress").textContent()) === "0/1 done");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-project-dark.png" });

  await page.waitForSelector("#side-peek .decision-card");
  await page.getByRole("tab", { name: /^Files/ }).click();
  check("open Task question stays visible on the Files tab", await page.locator("#side-peek .decision-card").isVisible());
  await page.getByRole("tab", { name: /^Activity$/ }).click();
  await page.evaluate(([tid, bot]) => window.__MOCK__.noteTask(tid, "Saved progress", bot, true), [taskId, piId]);
  await page.evaluate(([tid, bot]) => window.__MOCK__.noteTask(tid, "80/100 checks verified", bot, true), [taskId, piId]);
  await page.waitForTimeout(3100);
  check("Task overview keeps Goal only without duplicating Activity progress",
    await page.locator("#side-peek .task-progress").count() === 0
    && await page.evaluate(() => {
      const labels = [...document.querySelectorAll("#side-peek .task-overview dt")];
      return labels.length === 1 && labels.every((dt) => {
        const p = dt.nextElementSibling?.querySelector("p");
        return !p || Math.abs(dt.getBoundingClientRect().top - p.getBoundingClientRect().top) <= 6;
      });
    }));
  const progress = page.locator("#side-peek .timeline-item").filter({ hasText: "Saved progress" });
  check("Task progress shows the Bot author without a Quiet badge",
    (await progress.locator(".timeline-author").textContent()) === "@pi"
    && await progress.locator(".timeline-quiet").count() === 0);
  check("Task Side Peek shows Completion criteria, Decision card, and chronological Timeline",
    (await page.locator("#side-peek .criteria-box").textContent()).includes("500 concurrent")
    && (await page.locator("#side-peek .decision-card").textContent()).includes("Approve merging PR #159")
    && (await page.locator("#side-peek .timeline-list").textContent()).includes("80/100 checks verified"));

  check("Task status Timeline reads the real to/text Record shape",
    await page.evaluate(() => {
      const record = window.__STATE__.taskRecords.get(`task:${window.__STATE__.tasks[0].id}`)?.find((entry) => entry.content?.type === "task_status");
      return record?.content?.type === "task_status"
        && record.content.from === "in_progress"
        && record.content.to === "waiting"
        && record.content.text === "Waiting on release decision"
        && !Object.hasOwn(record.content, "status")
        && !Object.hasOwn(record.content, "note");
    })
    && (await page.locator("#side-peek .timeline-list").textContent()).includes("Waiting on release decision"));

  const firstDecision = page.locator(`#side-peek .decision-card[data-ask-seq="${askSeq}"]`);
  check("a fresh Decision has no selected option and cannot be sent",
    await firstDecision.locator("input:checked").count() === 0
    && await firstDecision.getByRole("button", { name: "Send reply" }).isDisabled());
  await firstDecision.locator("input[type='radio'][value='Wait']").check();
  await firstDecision.locator("button[type='submit']").click();
  await page.waitForFunction(([tid, seq]) => window.__STATE__.calls.some((c) => c.cmd === "task_note" && c.args.task === tid && c.args.replyTo === seq), [taskId, askSeq]);
  check("answering a Decision card sends the explicitly selected option",
    await page.evaluate(([tid, seq]) => [...window.__STATE__.calls].reverse().find((c) => c.cmd === "task_note" && c.args.task === tid && c.args.replyTo === seq)?.args.text === "Wait", [taskId, askSeq]));
  await page.waitForFunction(() => document.querySelector("#side-peek .decision-card") === null);
  check("answering inline Decision card sends replyTo task_note and clears ask", true);

  await page.getByRole("button", { name: "Unassign @reviewer" }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 1);
  const freeAskSeq = await page.evaluate(([tid, author]) => window.__MOCK__.taskAsk(tid, "Add any release caveat", ["Merge & Release", "Wait"], author), [taskId, revId]);
  await page.waitForSelector(`#side-peek .decision-card[data-ask-seq="${freeAskSeq}"]`);
  const freeDecision = page.locator(`#side-peek .decision-card[data-ask-seq="${freeAskSeq}"]`);
  await freeDecision.locator("input[type='radio'][value='__other__']").check();
  await freeDecision.locator("input[aria-label='Custom decision reply']").fill("Need a canary before release");
  await freeDecision.locator("button[type='submit']").click();
  await page.waitForFunction(([tid, seq]) => window.__STATE__.calls.some((c) => c.cmd === "task_note" && c.args.task === tid && c.args.replyTo === seq), [taskId, freeAskSeq]);
  check("answering Other sends the free reply to the asking Bot even if unassigned",
    await page.evaluate(([tid, seq, author]) => {
      const call = window.__STATE__.calls.findLast((c) => c.cmd === "task_note" && c.args.task === tid && c.args.replyTo === seq);
      return call?.args.text === "Need a canary before release" && call.args.to?.includes(author);
    }, [taskId, freeAskSeq, revId]));
  await page.waitForFunction(() => document.querySelector("#side-peek .decision-card") === null);

  // Comment composer @mention autocomplete
  const commentBox = page.locator("#side-peek [name='task_comment']");
  await commentBox.fill("Please double-check @rev");
  await commentBox.press("ArrowDown");
  await commentBox.press("Enter");
  const wakeHint = page.locator("#side-peek .task-comment-hint");
  check("the comment shows its full wake route before sending", (await wakeHint.textContent()).includes("@pi, @reviewer"));
  await commentBox.fill("Please double-check");
  check("removing the mention updates the visible wake route", (await wakeHint.textContent()) === "Wakes @pi");
  await commentBox.press("Enter");
  await page.waitForFunction((tid) => window.__STATE__.calls.some((c) => c.cmd === "task_note" && c.args.task === tid && c.args.text === "Please double-check"), taskId);
  check("removing an autocomplete mention removes that Bot from the wake route",
    await page.evaluate(([tid, rid]) => {
      const call = [...window.__STATE__.calls].reverse().find((c) => c.cmd === "task_note" && c.args.task === tid && c.args.text === "Please double-check");
      return !call?.args.to?.includes(rid);
    }, [taskId, revId]));

  const commentBoxAgain = page.locator("#side-peek [name='task_comment']");
  await commentBoxAgain.fill("请核对@rev");
  await commentBoxAgain.press("ArrowDown");
  await commentBoxAgain.press("Enter");
  await commentBoxAgain.press("Enter");
  await page.waitForFunction(([tid, rid]) => window.__STATE__.calls.some((c) => c.cmd === "task_note" && c.args.task === tid && c.args.text?.includes("@reviewer") && c.args.to?.includes(rid)), [taskId, revId]);
  check("Task Comment autocomplete wakes recipients after CJK text without a space", true);
  await page.waitForFunction(() => {
    const input = document.querySelector("#side-peek [name='task_comment']");
    return input?.textContent === "" && document.activeElement === input;
  });
  check("a sent Task comment clears the composer and keeps typing focus", true);

  const replySeq = Number(await progress.getAttribute("data-seq"));
  await progress.getByRole("button", { name: "Reply", exact: true }).click();
  check("Task follow-ups show the original note and the wake route",
    (await page.locator(".composer-reply").textContent()).includes("Saved progress")
    && (await wakeHint.textContent()).includes("@pi"));
  await commentBoxAgain.fill("Following up on the saved progress");
  await commentBoxAgain.press("Enter");
  await page.waitForFunction(([tid, seq, author]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "task_note" && args.task === tid && args.replyTo === seq && args.to?.includes(author)), [taskId, replySeq, piId]);
  check("Task follow-up stays attached to the exact note", true);
  const routedComment = page.locator("#side-peek .timeline-message").filter({ hasText: "Following up on the saved progress" });
  check("Task Activity renders e<seq> stamp and directional route without duplicate mentions",
    /^e\d+$/.test((await routedComment.locator(".timeline-seq").textContent()) || "")
    && (await routedComment.locator(".timeline-route").textContent())?.includes("→ @pi")
    && await routedComment.locator(".timeline-woke").count() === 0
    && await page.locator("#side-peek .timeline-new-divider").count() === 0);
  await commentBoxAgain.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([new Uint8Array([0, 42, 255])], "sample.bin", { type: "application/octet-stream" }));
    input.dispatchEvent(new DragEvent("drop", { bubbles: true, dataTransfer: transfer }));
  });
  await page.locator("#side-peek").getByRole("button", { name: "Send comment" }).click();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("button", { name: "sample.bin", exact: true }).click(),
  ]);
  check("a file dropped onto a Task can be sent and downloaded byte-for-byte",
    download.suggestedFilename() === "sample.bin" && (await readFile(await download.path())).equals(Buffer.from([0, 42, 255])));

  const status = page.locator("#side-peek select[name='status']");
  const statusCalls = await page.evaluate(() => window.__STATE__.calls.filter((c) => c.cmd === "task_status").length);
  await status.selectOption("delivered");
  await page.waitForSelector("#side-peek input[name='status_reason']");
  check("choosing Delivered requires an explicit reason before writing status",
    await page.evaluate((count) => window.__STATE__.calls.filter((c) => c.cmd === "task_status").length === count, statusCalls)
    && await page.getByRole("button", { name: "Mark delivered" }).isDisabled());
  check("closing a Task explains what happens to Workers", await page.getByText("Closing this Task stops any active Workers.").isVisible());
  const reason = page.locator("#side-peek input[name='status_reason']");
  await reason.press("Escape");
  check("Escape closes the status form and keeps the Task pane open",
    await reason.count() === 0 && await status.evaluate((node) => node === document.activeElement));
  await status.selectOption("delivered");
  await reason.waitFor();
  check("Status select stays uncrushed when status reason form expands",
    await status.evaluate((node) => node.getBoundingClientRect().width >= 100));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-delivery-dark.png" });
  await reason.fill("Verified the release candidate.");
  await page.getByRole("button", { name: "Mark delivered", exact: true }).click();
  await page.waitForFunction((tid) => window.__STATE__.calls.some((c) => c.cmd === "task_status" && c.args.task === tid && c.args.set === "delivered"), taskId);
  check("Delivered confirmation writes only after the reason is submitted", true);
  await page.waitForFunction(() => document.querySelector("#workspace-view .project-progress")?.textContent === "1/1 done");
  check("Project header completion counter updates when Task is delivered", true);

  // Completed Worker output remains in Workers tab without an inline drawer.
  await page.getByRole("tab", { name: /^Workers/ }).click();
  const completedRun = page.locator("#side-peek .worker-run-item").filter({ hasText: "codex run completed" });
  await completedRun.scrollIntoViewIfNeeded();
  await completedRun.locator("> summary").click();
  check("past Worker report stays readable in Workers tab",
    await completedRun.isVisible()
    && (await completedRun.textContent()).includes("Verified 500 appends cleanly.")
    && /^e\d+$/.test((await completedRun.locator(".worker-meta-anchor").textContent()) || "")
    && await page.locator("#side-peek .workers-drawer, #side-peek .worker-history").count() === 0);
  await page.getByRole("button", { name: "Close Task" }).click();
  await page.evaluate(([tid, bot]) => window.__MOCK__.noteTask(tid, "Post-delivery verification note", bot, true), [taskId, piId]);
  // Finished groups stay collapsed by default; expand Done to revisit the Task.
  await page.locator("#workspace-view .task-group", { hasText: "Done" }).locator("summary").click();
  await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"]`).click();
  await page.getByRole("tab", { name: /^Activity$/ }).click();
  await page.locator("#side-peek .timeline-new-divider").waitFor();
  check("revisiting a Task after a new Bot note surfaces the New activity divider",
    await page.locator("#side-peek .timeline-item.is-new").filter({ hasText: "Post-delivery verification note" }).isVisible());
});

await runScenario("Split View Bot terminal + HTML deliverable preview + Light canvas", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Release");
  await createTask(page, "Check walkthrough deliverable", "Confirm sandboxed HTML preview survives poll.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  const activityTab = page.getByRole("tab", { name: /^Activity$/ });
  const filesTab = page.getByRole("tab", { name: /^Files(?: \d+)?$/ });
  check("Task detail opens on Activity", await activityTab.getAttribute("aria-selected") === "true");
  check("Task detail keeps Files in a separate tab", await filesTab.count() === 1);
  check("the desktop title loads its bundled font without a remote request", await page.evaluate(async () => {
    const family = getComputedStyle(document.querySelector(".peek-title")).fontFamily.split(",")[0];
    const faces = await document.fonts.load(`800 26px ${family}`, "Tearoom");
    return faces.length === 1 && performance.getEntriesByType("resource").some((entry) =>
      /\.woff2$/.test(entry.name) && new URL(entry.name).origin === location.origin)
      && performance.getEntriesByType("resource").every((entry) => new URL(entry.name).origin === location.origin);
  }));
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-task-layout-light.png" });
  await activityTab.press("ArrowRight");
  await page.getByRole("tab", { name: /^Workers/ }).press("ArrowRight");
  check("Files tab becomes active without changing the Task", await filesTab.getAttribute("aria-selected") === "true"
    && (await page.locator("#side-peek .peek-title").textContent()).includes("Check walkthrough deliverable"));
  await page.getByRole("button", { name: /walkthrough\.html/ }).click();
  await page.waitForSelector("#file-drawer iframe.preview-html-frame");
  check("HTML deliverable preview opens sandboxed in the third pane", (await page.locator("#file-drawer iframe.preview-html-frame").getAttribute("sandbox")) === "");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.waitForFunction(() => document.querySelector("#file-drawer .preview-html-frame")?.srcdoc.includes('name="color-scheme" content="dark"'));
  check("an open HTML preview follows the dark system appearance", true);
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForFunction(() => document.querySelector("#file-drawer .preview-html-frame")?.srcdoc.includes('name="color-scheme" content="light"'));
  await page.evaluate((t) => window.__MOCK__.noteTask(t, "poll check"), taskId);
  await page.waitForTimeout(3300);
  check("deliverable preview stays open across 3-second poll", await page.locator("#file-drawer iframe.preview-html-frame").isVisible()
    && await filesTab.getAttribute("aria-selected") === "true");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-deliverable-light.png" });
  const hidePreview = page.getByRole("button", { name: /walkthrough\.html Hide/ });
  check("the deliverable uses one expanded preview control", await hidePreview.count() === 1
    && await page.getByRole("button", { name: "Hide", exact: true }).count() === 0);
  await hidePreview.press("Enter");
  check("the file button collapses its preview from the keyboard", !await page.locator("#file-drawer iframe.preview-html-frame").isVisible());
  await activityTab.click();
  check("Activity tab restores the Task timeline", await activityTab.getAttribute("aria-selected") === "true"
    && (await page.locator("#side-peek .timeline-section").count()) === 1);

  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector("#workspace-view .bot-direct-page");
  const viewWidthBeforeTerminal = await page.evaluate(() => document.getElementById("workspace-view").getBoundingClientRect().width);
  await page.getByRole("button", { name: "Bot menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Open terminal", exact: true }).click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForTimeout(300);
  const rects = await page.evaluate(() => ({
    view: document.getElementById("workspace-view").getBoundingClientRect().toJSON(),
    rail: document.getElementById("workspace-rail").getBoundingClientRect().toJSON(),
    drawer: document.getElementById("drawer").getBoundingClientRect().toJSON(),
    innerWidth: window.innerWidth,
    titleFits: (() => {
      const node = document.querySelector("#workspace-view .room-title");
      return Boolean(node && node.scrollWidth <= node.clientWidth);
    })(),
  }));
  check("Bot terminal opens as a right overlay without squeezing the main canvas",
    Math.abs(rects.view.width - viewWidthBeforeTerminal) <= 1
    && rects.drawer.width > 300 && rects.drawer.left >= rects.rail.right - 1
    && rects.drawer.right <= rects.innerWidth + 1,
    JSON.stringify({ viewWidthBeforeTerminal, rects }));
  check("Short Bot title is not truncated beside overlay terminal", rects.titleFits);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-light.png" });
}, { viewport: { width: 1280, height: 820 }, colorScheme: "light" });

await runScenario("Terminal target toggle, switching, and bounded scroll", async (page) => {
  await page.addInitScript(() => localStorage.setItem("tearoom.drawerWidth", "2000px"));
  await openWorkspace(page);
  await createZeroBotProject(page, "Terminal layout");
  await createBotViaRail(page, "GLM-5.3-Flash");
  await page.locator("#rail-projects .rail-project-item").first().click();
  await page.waitForSelector("#workspace-view .task-board");
  await createTask(page, "Switch terminal target", "Exercise the shared terminal drawer.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  await page.evaluate(async ([bot, direct]) => {
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: direct, as: bot, text: "Working on **#1** now. PR #1, **PR** #1, commit #1, step #1, line #1, `#1`, ``show #1``, and #999 stay plain.\n\n```text\n#1\n```\n~~~text\n#1\n~~~" });
  }, await page.evaluate(() => [window.__STATE__.bots[0].id, window.__STATE__.bots[0].directProjectId]));
  await page.evaluate(async (task) => {
    await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task, agent: "pi", prompt: "Check the terminal layout" });
  }, taskId);

  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector("#workspace-view .bot-direct-page");
  const openBotTerminal = async () => {
    await page.getByRole("button", { name: "Bot menu", exact: true }).click();
    await page.getByRole("menuitem", { name: "Open terminal", exact: true }).click();
  };
  await openBotTerminal();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.keyboard.press("Escape");
  await page.waitForSelector("#drawer", { state: "hidden" });
  check("Escape closes the overlay terminal drawer cleanly", true);

  await openBotTerminal();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(() => window.__STATE__.calls.some(({ cmd }) => cmd === "attach_panel"));
  check("Bot terminal drawer keeps no restart action in its top bar",
    await page.locator("#drawer-stop").count() === 0 && await page.locator("#drawer-restart").count() === 0);
  await page.waitForTimeout(350);
  await page.locator(`#workspace-view .task-link[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.getByRole("tab", { name: /^Workers/ }).click();
  const workerTerminal = page.locator("#side-peek .active-worker-row button[aria-label='Open Worker terminal']").first();
  await workerTerminal.waitFor();
  await workerTerminal.click();
  await page.waitForFunction(() => document.querySelector("#drawer-title")?.textContent.includes("worker-1"));
  await page.waitForFunction(() => window.__STATE__.calls.some(({ cmd, args }) => cmd === "attach_panel" && args.worker === "worker-1"));
  check("clicking a different Worker target switches the existing drawer", await page.locator("#drawer-title").textContent().then((text) => text.includes("worker-1")));
  const switchCalls = await page.evaluate(() => window.__STATE__.calls.map(({ cmd, args }) => ({ cmd, args })));
  check("switching targets detaches the previous terminal session",
    switchCalls.some(({ cmd }) => cmd === "detach_panel")
      && switchCalls.some(({ cmd, args }) => cmd === "attach_panel" && args.worker === "worker-1"));
  await page.evaluate(([task, worker]) => window.__MOCK__.addNeedsYou(task, {
    reason: "blocked", worker, state: "blocked",
  }), [taskId, "worker-1"]);
  const blockedStrip = page.locator("#side-peek .active-worker-needs");
  await blockedStrip.waitFor();
  check("blocked active Worker raises a concise Needs you action in the top bar",
    (await blockedStrip.textContent()).includes("Needs you")
    && await blockedStrip.getByRole("button", { name: "Open terminal" }).isVisible());

  await page.waitForSelector("#drawer-term .xterm-viewport");
  const initialDrawer = await page.evaluate(() => {
    const width = document.getElementById("drawer").getBoundingClientRect().width;
    const stageWidth = Math.max(320, innerWidth - document.querySelector(".rail").getBoundingClientRect().width - 1);
    const max = Math.max(320, stageWidth > 640 ? stageWidth - 320 : stageWidth > 440 ? stageWidth - 80 : stageWidth);
    return { width, max };
  });
  check("remembered oversized Terminal width is clamped",
    initialDrawer.width >= 320 && initialDrawer.width <= initialDrawer.max + 1);
  const drawerResize = page.locator("#drawer-resize");
  await drawerResize.focus();
  await page.keyboard.press("Home");
  await page.waitForFunction(() => Math.round(document.getElementById("drawer").getBoundingClientRect().width) === 320);
  await page.keyboard.press("ArrowLeft");
  await page.waitForFunction(() => document.getElementById("drawer").getBoundingClientRect().width > 320);
  await page.keyboard.press("End");
  check("Terminal separator supports keyboard sizing and remembers its width",
    await page.evaluate(() => Number(localStorage.getItem("tearoom.drawerWidth"))
      === Math.round(document.getElementById("drawer").getBoundingClientRect().width)));

  for (const [width, height] of [[1440, 820], [1280, 800], [1024, 768], [760, 620]]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(180);
    const metrics = await page.evaluate(() => {
      const app = document.getElementById("app");
      const drawer = document.getElementById("drawer");
      const term = document.getElementById("drawer-term");
      const peek = document.getElementById("side-peek");
      const peekPanel = peek.querySelector(".peek-panel");
      const peekScroll = peek.querySelector(".peek-scroll");
      const viewport = document.querySelector("#drawer-term .xterm-viewport");
      const rail = document.querySelector(".rail");
      const visible = (node) => Boolean(node?.offsetWidth) && getComputedStyle(node).visibility !== "hidden";
      const drawerRect = drawer.getBoundingClientRect();
      const stageWidth = Math.max(320, innerWidth - rail.getBoundingClientRect().width - 1);
      return {
        drawer: drawerRect.width,
        drawerInside: drawerRect.left >= -1 && drawerRect.right <= innerWidth + 1,
        max: Math.max(320, stageWidth > 640 ? stageWidth - 320 : stageWidth > 440 ? stageWidth - 80 : stageWidth),
        noPageOverflow: [document.documentElement, document.body, app].every((node) =>
          node.scrollWidth <= node.clientWidth + 1 && node.scrollHeight <= node.clientHeight + 1),
        appOverflow: getComputedStyle(app).overflow,
        rightHandles: ["peek-resize", "drawer-resize"].filter((id) => visible(document.getElementById(id))).length,
        peekHandleVisible: visible(document.getElementById("peek-resize")),
        composerResize: getComputedStyle(document.querySelector("#side-peek [name='task_comment']")).resize,
        drawerOverflow: getComputedStyle(drawer).overflow,
        termOverflow: getComputedStyle(term).overflow,
        viewportOverflowY: viewport && getComputedStyle(viewport).overflowY,
        drawerFits: drawer.scrollHeight <= drawer.clientHeight + 1,
        termFits: term.scrollHeight <= term.clientHeight + 1,
        peekOverflow: getComputedStyle(peekPanel).overflow,
        peekScrollOverflowY: getComputedStyle(peekScroll).overflowY,
        peekFits: peekPanel.scrollHeight <= peekPanel.clientHeight + 1,
      };
    });
    check(`${width}px: open Task Peek and Terminal cause no page overflow`,
      metrics.noPageOverflow && metrics.drawerInside && metrics.appOverflow === "hidden"
      && (width <= 760 || metrics.drawer <= metrics.max + 1), JSON.stringify(metrics));
    check(`${width}px: at most one right-hand resize handle is visible`,
      metrics.rightHandles === (width > 760 ? 1 : 0) && !metrics.peekHandleVisible);
    check(`${width}px: Task comment composer has no native resize corner`, metrics.composerResize === "none");
    check(`${width}px: Terminal viewport is the drawer's only scroll area`,
      metrics.drawerOverflow === "hidden" && metrics.termOverflow === "hidden"
      && ["auto", "scroll"].includes(metrics.viewportOverflowY)
      && metrics.drawerFits && metrics.termFits);
    check(`${width}px: Task Peek keeps one vertical scroll owner`,
      metrics.peekOverflow === "hidden" && metrics.peekScrollOverflowY === "auto" && metrics.peekFits);
    await page.screenshot({ animations: "disabled", path: `/tmp/tearoom-layout-${width}.png` });
  }

  await page.evaluate(() => document.getElementById("app").style.setProperty("--peek-preference", "660px"));
  for (const width of [761, 980, 981, 1320, 1321, 1920]) {
    await page.setViewportSize({ width, height: 800 });
    await page.waitForTimeout(120);
    const overflow = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px breakpoint boundary with wide saved Peek has no horizontal overflow`, overflow);
  }

  check("rail navigation and Bots share one vertical scroll container", await page.evaluate(() => {
    const scroll = document.getElementById("rail-scroll");
    const bots = document.querySelector(".rail-bots-section");
    return getComputedStyle(scroll).overflowY === "auto" && getComputedStyle(bots).overflowY === "visible";
  }));

  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });
  await page.locator("#side-peek .peek-bar button[aria-label='Close Task']").click();
  await page.waitForSelector("#side-peek", { state: "hidden" });
  await page.locator("#rail-projects .rail-project-item").first().click();
  await page.waitForSelector("#workspace-view .task-board");
  check("Task Board retains the outer view as its vertical scroller",
    await page.locator("#workspace-view").evaluate((node) => getComputedStyle(node).overflowY === "auto"));

  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  await page.evaluate((direct) => window.__MOCK__.ask(direct, "Keep the question in the transcript scroll.", ["Yes", "No"]), directId);
  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector("#workspace-view .thread-view");
  await page.waitForSelector(".thread-questions");
  check("Direct Chat and its open questions share the transcript scroll", await page.evaluate(() => {
    const view = document.getElementById("workspace-view");
    const records = document.querySelector(".thread-records");
    const questions = document.querySelector(".thread-questions");
    return getComputedStyle(view).overflow === "hidden"
      && getComputedStyle(records).overflowY === "auto"
      && questions.parentElement === records
      && getComputedStyle(document.querySelector(".project-composer [name='project_message']")).resize === "none"
      && !["auto", "scroll"].includes(getComputedStyle(questions).overflowY);
  }));
  await page.locator("#rail-projects .rail-project-item").first().click();
  const filter = page.getByRole("searchbox", { name: "Filter Tasks" });
  const rows = page.locator("#workspace-view .task-row");
  await filter.fill("no-matching-task");
  check("Project Task search filters out unmatched rows", await rows.count() === 0);
  await filter.fill("");
  check("Clearing Project Task search restores matching rows", await rows.count() > 0);
  await page.evaluate(() => window.__MOCK__.wake(window.__STATE__.projects.find((p) => !p.directBotId).id, "Verify wake row width"));
  await page.waitForSelector("#workspace-view .wake-row");
  check("Project Wake rows use readable main column width",
    await page.locator("#workspace-view .wake-row .task-row-main").evaluate((node) => node.getBoundingClientRect().width >= 120));
}, { viewport: { width: 1440, height: 820 }, colorScheme: "dark" });

await runScenario("Resizable navigation, board, and Task panes", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Resizable workspace");
  const boardWidthBeforePeek = await page.evaluate(() => document.getElementById("workspace-view").getBoundingClientRect().width);
  await createTask(page, "Check pane sizing", "Resize the navigation and Task panes without losing the Task.");

  const railResize = page.locator("#rail-resize");
  const peekResize = page.locator("#peek-resize");
  check("Desktop panes expose keyboard and pointer resize handles",
    await railResize.count() === 1 && await peekResize.count() === 1
    && await railResize.getAttribute("role") === "separator"
    && await peekResize.getAttribute("role") === "separator"
    && await railResize.getAttribute("aria-orientation") === "vertical"
    && await peekResize.getAttribute("aria-orientation") === "vertical");
  await page.mouse.move(1, 1);
  check("resize dividers stay quiet until they are in use",
    await railResize.evaluate((node) => getComputedStyle(node, "::after").opacity === "0"));

  const widths = () => page.evaluate(() => ({
    rail: document.querySelector(".rail")?.getBoundingClientRect().width || 0,
    peek: document.querySelector(".side-peek")?.getBoundingClientRect().width || 0,
    view: document.getElementById("workspace-view")?.getBoundingClientRect().width || 0,
  }));
  const initial = await widths();
  check("opening Task Side Peek does not squeeze the Project Board",
    Math.abs(initial.view - boardWidthBeforePeek) <= 1);
  await railResize.focus();
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction((before) => (document.querySelector(".rail")?.getBoundingClientRect().width || 0) > before, initial.rail);
  const afterRail = await widths();
  check("Navigation pane responds to ArrowRight", afterRail.rail > initial.rail);

  await peekResize.focus();
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction((before) => (document.querySelector(".side-peek")?.getBoundingClientRect().width || 0) < before, initial.peek);
  const afterKeyboard = await widths();
  check("Task pane responds to ArrowRight", afterKeyboard.peek < initial.peek);

  const handle = await peekResize.boundingBox();
  if (!handle) throw new Error("Task pane resize handle has no box");
  await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2);
  await page.mouse.down();
  await page.mouse.move(handle.x - 90, handle.y + handle.height / 2);
  await page.mouse.up();
  await page.waitForFunction((before) => (document.querySelector(".side-peek")?.getBoundingClientRect().width || 0) > before, afterKeyboard.peek);
  check("Task pane responds to pointer drag", (await widths()).peek > afterKeyboard.peek);
  check("Resizing keeps the selected Task open", await page.locator("#side-peek .peek-title").textContent() === "Check pane sizing");
  check("Pane widths are remembered", await page.evaluate(() =>
    Number(localStorage.getItem("tearoom.workspace-rail.width")) === Math.round(document.querySelector(".rail").getBoundingClientRect().width)
    && Number(localStorage.getItem("tearoom.side-peek.width")) === Math.round(document.querySelector(".side-peek").getBoundingClientRect().width)));
  await peekResize.press("End");
  check("The board keeps its full stage width when Task Peek hits max width",
    Math.abs((await page.locator("#workspace-view").boundingBox()).width - afterRail.view) <= 1);
  for (let step = 0; step < 7; step++) await peekResize.press("ArrowRight");
  await railResize.press("ArrowLeft");
  await page.evaluate(async () => {
    const task = window.__STATE__.tasks[0];
    const bot = window.__STATE__.bots[0];
    await window.__TAURI_INTERNALS__.invoke("task_update", { task: task.id, assignBots: [bot.id] });
    await window.__TAURI_INTERNALS__.invoke("task_status", { task: task.id, set: "waiting", text: "Waiting for a decision" });
    window.__MOCK__.noteTask(task.id, "First batch verified.\n\n" + "Failure logs are available for review. ".repeat(8), bot.id, true);
    window.__MOCK__.noteTask(task.id, "80/100 checked · 72 passed · 7 failed · 1 for review.", bot.id, true);
    window.__MOCK__.noteTask(task.id, "Please keep the failure logs.");
    window.__MOCK__.taskAsk(task.id, "How should we handle the remaining checks?", ["Summarize the 80 checks", "Run the remaining 20"], bot.id);
  });
  await page.waitForSelector("#side-peek .decision-card");
  check("Owner and Bot comments have distinct presentation",
    await page.locator(".timeline-message.is-owner").filter({ hasText: "Please keep the failure logs." }).count() === 1
    && await page.locator(".timeline-message:not(.is-owner)").filter({ hasText: "80/100 checked" }).count() === 1);
  const report = page.locator(".timeline-message-details");
  await report.locator("summary").click();
  check("Long Bot updates can be expanded", await report.locator(".timeline-message-full").isVisible());
  await report.locator("summary").click();
  await page.locator("#side-peek .peek-title").click();
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-resizable-light.png" });
}, { viewport: { width: 1280, height: 820 }, colorScheme: "light" });

await runScenario("Bot session reset and workspace runtime recovery", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page);
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await page.evaluate(([project, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", {
    project, text: "A stuck prompt", to: [bot],
  }), [directId, botId]);
  await page.getByText("A stuck prompt", { exact: true }).waitFor();

  const menuSummary = page.locator(".bot-direct-page [aria-label='Bot menu']");
  await menuSummary.click();
  await page.getByRole("menuitem", { name: "New session", exact: true }).click();
  await page.waitForSelector(".session-reset-divider");
  check("New session appends and renders a subtle boundary without hiding durable history",
    (await page.locator(".session-reset-divider").textContent()).includes("New session")
    && await page.getByText("A stuck prompt", { exact: true }).count() === 1);
  const newSessionCall = await page.evaluate(() => window.__STATE__.calls.find((call) => call.cmd === "project_new_session"));
  check("New session IPC explicitly confirms the destructive context boundary",
    newSessionCall?.args?.confirm === true && newSessionCall?.args?.project === directId);

  await menuSummary.click();
  check("the Bot menu no longer duplicates runtime recovery actions",
    await page.getByRole("menuitem", { name: "Restart Bot session", exact: true }).count() === 0
    && await page.getByRole("menuitem", { name: "Retry / reset delivery", exact: true }).count() === 0);
  await page.keyboard.press("Escape");

  await page.evaluate(() => { window.__STATE__.serviceError = "cleanup failed: hc unavailable"; });
  await page.waitForSelector("#workspace-notice [data-action='open-runtime-recovery']");
  await page.locator("#workspace-notice").getByRole("button", { name: "Runtime & recovery" }).click();
  await page.waitForSelector(".workspace-settings .runtime-recovery");
  await page.waitForSelector(".runtime-status-card[data-runtime='service'][data-state='live']");
  await page.waitForSelector(".runtime-status-card[data-runtime='hc'][data-state='live']");
  check("Settings shows live service and hc status with the workspace error",
    (await page.locator(".runtime-status-card[data-runtime='service']").textContent()).includes("Running")
    && (await page.locator(".runtime-status-card[data-runtime='hc']").textContent()).includes("Reachable")
    && (await page.locator(".runtime-recovery [role='alert']").textContent()).includes("cleanup failed"));

  await page.getByRole("button", { name: "Restart service", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "service_restart"));
  check("Restart service is wired to the runtime IPC surface",
    await page.evaluate(() => window.__STATE__.calls.some((call) => call.cmd === "service_restart")));

  await page.getByRole("button", { name: "Restart hc core", exact: true }).click();
  check("hc restart requires an inline second confirmation and warns about terminals",
    await page.getByText("Active terminals will close. Confirm to restart hc.").isVisible()
    && !(await page.evaluate(() => window.__STATE__.calls.some((call) => call.cmd === "hc_restart"))));
  await page.getByRole("button", { name: "Confirm restart hc core", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((call) => call.cmd === "hc_restart"));
  check("Confirmed hc restart sends explicit confirmation",
    await page.evaluate(() => window.__STATE__.calls.some((call) => call.cmd === "hc_restart" && call.args.confirm === true)));
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

await runScenario("Agent picker + workspace Settings at the minimum desktop width", async (page) => {
  await openWorkspace(page);
  await page.locator("#add-bot-btn").click();
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");

  const agentSelect = page.locator("#modal-host select[name='bot_agent']");
  await agentSelect.waitFor();
  const groups = await agentSelect.locator("optgroup").evaluateAll((nodes) => nodes.map((node) => node.label));
  check("Agent picker groups the long list as Installed and Not installed",
    groups.includes("Installed") && groups.includes("Not installed")
    && await agentSelect.locator("option").count() >= 40);
  check("Agent picker defaults to the configured Agent",
    await agentSelect.inputValue() === "pi");

  const launchInput = page.locator("#modal-host textarea[name='launch_command']");
  check("Bot form exposes Launch command directly without per-harness model or effort pickers",
    await launchInput.isVisible()
    && await launchInput.inputValue() === "pi"
    && await page.locator("#modal-host [name='bot_model']").count() === 0
    && await page.locator("#modal-host [name='bot_effort']").count() === 0);

  await agentSelect.focus();
  await agentSelect.press("l");
  await page.waitForFunction(() => document.querySelector("select[name='bot_agent']")?.value === "late-agent");
  check("Agent picker reaches the late Agent from the keyboard and populates its base command",
    await launchInput.inputValue() === "late-agent --profile safe");
  await launchInput.fill("late-agent --profile safe --model late-model");
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-agent-picker.png" });
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#workspace-view .bot-direct-page");
  check("saving the late Agent preserves its edited launch command",
    await page.evaluate(() => JSON.stringify(window.__STATE__.bots[0].command)
      === JSON.stringify(["late-agent", "--profile", "safe", "--model", "late-model"])),
  );

  await page.locator("#workspace-settings-button").click();
  await page.waitForSelector("#workspace-view .workspace-settings h1");
  check("global Settings is reachable from the workspace rail",
    await page.locator("#workspace-view .workspace-settings h1").textContent() === "Settings");
  const appearance = page.locator("#workspace-view .workspace-settings select[name='appearance']");
  check("Settings exposes System, Light, and Dark appearance choices",
    await appearance.locator("option").evaluateAll((nodes) => nodes.map((node) => node.value).sort().join(",")
      === "dark,light,system"));
  const themeSelect = page.locator("#workspace-view .workspace-settings select[name='theme']");
  check("Settings exposes Celadon, Ink, Warm Stone, and Slate theme presets",
    await themeSelect.locator("option").evaluateAll((nodes) => nodes.map((node) => node.value).sort().join(",")
      === "celadon,ink,slate,stone"));
  const piModel = page.locator("input[name='worker_model_pi']");
  check("Settings starts with the saved Pi Worker Agent only",
    await piModel.isVisible()
    && await page.locator("input[name^='worker_model_']").count() === 1
    && await page.locator("input[name='worker_model_codex']").count() === 0);
  await page.locator("#workspace-view .worker-add > summary").click();
  const codexAdd = page.locator("input[name='worker_add_codex']");
  await codexAdd.waitFor();
  await codexAdd.check();
  await page.getByRole("button", { name: "Add selected", exact: true }).click();
  const codexModel = page.locator("input[name='worker_model_codex']");
  await codexModel.waitFor();
  await codexModel.fill("gpt-test");
  await page.getByRole("button", { name: "Save Worker access", exact: true }).click();
  await page.getByText("Worker access saved.").waitFor();
  check("Worker access saves through IPC into workspace policy",
    await page.evaluate(() => window.__STATE__.workerPolicy.agents.codex.allowed === true
      && window.__STATE__.workerPolicy.agents.codex.model === "gpt-test"));
  const workspacePath = page.locator("#workspace-view .workspace-settings input[name='workspace_path']");
  check("Settings makes the workspace path discoverable and copyable",
    await workspacePath.inputValue() === "/tmp/tearoom-format6"
    && await workspacePath.isEditable() === false
    && await page.getByRole("button", { name: "Copy path", exact: true }).count() === 1);
  await page.getByRole("button", { name: "Copy path", exact: true }).click();
  check("Copy path copies the visible workspace path",
    await page.evaluate(async () => (await navigator.clipboard.readText()) === "/tmp/tearoom-format6"));

  // Remote pairing: cancel must reconcile a live session, not claim the invite vanished.
  const remote = page.locator("#settings-remote");
  await remote.getByRole("button", { name: "Connect phone", exact: true }).click();
  const remoteCancel = remote.getByRole("button", { name: "Cancel", exact: true });
  await remoteCancel.waitFor();
  await page.evaluate(() => window.__MOCK__.armConnectedRemote());
  await remoteCancel.click();
  const disconnect = remote.getByRole("button", { name: "Disconnect", exact: true });
  await disconnect.waitFor();
  check("cancel while a phone session is live reconciles to Connected and keeps the session",
    (await remote.textContent()).includes("Connected")
    && (await remote.getByText("Pairing invitation canceled.", { exact: true }).count()) === 0);
  await disconnect.click();
  await remote.getByRole("button", { name: "Connect phone", exact: true }).waitFor();
  check("Disconnect ends the remote session and returns to pairing",
    (await remote.getByRole("button", { name: "Disconnect", exact: true }).count()) === 0);
  await remote.getByRole("button", { name: "Connect phone", exact: true }).click();
  await remote.getByRole("button", { name: "Cancel", exact: true }).waitFor();
  await remote.getByRole("button", { name: "Cancel", exact: true }).click();
  await remote.getByText("Pairing invitation canceled.", { exact: true }).waitFor();
  check("cancel with no connected session confirms the invitation was canceled",
    await remote.getByRole("button", { name: "Connect phone", exact: true }).isVisible());

  const initialBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await appearance.selectOption("light");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light");
  const lightBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await appearance.selectOption("dark");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "dark");
  const darkBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await appearance.selectOption("system");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "dark");
  const systemBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  check("Settings applies Light, Dark, and System to the document theme",
    lightBg !== darkBg && darkBg === initialBg && systemBg === darkBg);

  await appearance.selectOption("light");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light");
  const initialAccent = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent").trim());
  await themeSelect.selectOption("stone");
  await page.waitForFunction(() => document.documentElement.dataset.theme === "stone");
  const stoneAccent = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent").trim());
  check("Settings applies theme preset changes immediately",
    stoneAccent !== initialAccent);
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-workspace-settings.png" });
  await page.reload({ waitUntil: "networkidle" });
  await page.waitForSelector("#app:not([hidden])");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light" && document.documentElement.dataset.theme === "stone");
  check("Settings preference persists across a full reload",
    await page.evaluate(() => document.documentElement.dataset.appearance === "light" && document.documentElement.dataset.theme === "stone"));
  await page.keyboard.press("Control+,");
  await page.waitForSelector("#workspace-view .workspace-settings select[name='appearance']");
  check("reopened Settings reflects the persisted appearance and theme choice",
    await page.locator("#workspace-view .workspace-settings select[name='appearance']").inputValue() === "light"
    && await page.locator("#workspace-view .workspace-settings select[name='theme']").inputValue() === "stone");
}, { viewport: { width: 760, height: 620 }, colorScheme: "dark", reducedMotion: true });

await runScenario("Task keyboard focus at the minimum desktop width", async (page) => {
  await openWorkspace(page);
  await createZeroBotProject(page, "Design Review");
  await createTask(page, "Review the desktop handoff", "Verify the pending decision and the final deliverable.");
  const row = page.getByRole("button", { name: /Review the desktop handoff/ });
  await page.getByRole("button", { name: "Close Task" }).press("Escape");
  await row.press("Enter");
  const close = page.getByRole("dialog", { name: "Review the desktop handoff" }).getByRole("button", { name: "Close Task" });
  await close.waitFor();
  check("narrow Task opens with keyboard focus and hides the covered board",
    await close.evaluate((node) => node === document.activeElement) && !await row.isVisible());
  await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-check-task-narrow.png" });
  await page.keyboard.press("Escape");
  await row.waitFor();
  check("Escape returns keyboard focus to the originating Task row", await row.evaluate((node) => node === document.activeElement));
}, { viewport: { width: 760, height: 620 }, colorScheme: "light", reducedMotion: true });

await runScenario("Unified composer mentions, IME, multiline, undo, and drafts", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  const piId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await createZeroBotProject(page, "Composer Contracts");
  await createTask(page, "Composer draft task", "Verify the shared editor contract.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  const box = page.locator("#side-peek [name='task_comment']");
  await box.waitFor();
  check("the shared editor exposes the stable textbox name and has no native resize grip",
    await box.getAttribute("aria-label") === "Task comment"
    && await box.evaluate((node) => node.matches(".composer-input[contenteditable='true']")
      && getComputedStyle(node).resize === "none"));

  await box.fill("IME must not send");
  const notesBeforeIme = await page.evaluate(() => window.__STATE__.calls.filter((c) => c.cmd === "task_note").length);
  await box.evaluate((node) => {
    node.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true, data: "" }));
    const event = new KeyboardEvent("keydown", {
      key: "Enter", code: "Enter", bubbles: true, cancelable: true, isComposing: true,
    });
    Object.defineProperty(event, "keyCode", { get: () => 229 });
    node.dispatchEvent(event);
    node.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "候选" }));
  });
  await page.waitForTimeout(100);
  check("Enter confirming an IME composition never submits the comment",
    await page.evaluate((count) => window.__STATE__.calls.filter((c) => c.cmd === "task_note").length === count, notesBeforeIme)
    && (await box.textContent()) === "IME must not send");

  await box.fill("undo target");
  await box.press(`${mod}+z`);
  await page.waitForFunction(() => document.querySelector("#side-peek [name='task_comment']")?.textContent === "");
  await box.press(`${mod}+Shift+z`);
  check("ProseMirror history provides native undo and redo", (await box.textContent()) === "undo target");

  await box.fill("@p");
  const listbox = page.getByRole("listbox");
  await listbox.waitFor();
  const option = listbox.getByRole("option").first();
  check("mention suggestions expose listbox selection state",
    await option.getAttribute("aria-selected") === "true"
    && (await option.textContent()).includes("@pi"));
  await box.press("Enter");
  await page.locator("#side-peek .mention-chip").waitFor();
  check("an accepted mention is one atomic inline node",
    await page.locator("#side-peek .mention-chip").count() === 1
    && await page.locator("#side-peek .mention-chip").getAttribute("data-id") === piId);
  await box.press("Backspace");
  await box.press("Backspace");
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .mention-chip").length === 0);
  check("Backspace removes the mention token atomically", true);

  await box.fill("@p");
  await listbox.waitFor();
  await box.press("Escape");
  await listbox.waitFor({ state: "detached" });
  check("Escape closes only the mention popup without closing Task Side Peek",
    await page.locator("#side-peek:not([hidden])").isVisible());

  await box.fill("draft first");
  await box.press("Shift+Enter");
  await box.pressSequentially("draft second");
  await box.evaluate((node) => { node.dataset.draftMarker = "kept"; });
  await page.evaluate((id) => window.__TAURI_INTERNALS__.invoke("task_update", {
    task: id, title: "Composer draft revised",
  }), taskId);
  await page.waitForTimeout(3300);
  // React reconciliation keeps the focused editor and its draft while the poll
  // refreshes Task data, so fresh state can land without rebuilding the composer.
  check("polling preserves a focused nonempty draft and its editor instance",
    await box.getAttribute("data-draft-marker") === "kept"
    && (await box.innerText()).includes("draft second")
    && (await page.locator(".peek-title").textContent()) === "Composer draft revised");
  await box.press("Escape");
  await page.waitForFunction(() => document.querySelector("#side-peek")?.hidden);
  await page.locator(`.task-row[data-task-id="${taskId}"]`).click();
  const reopened = page.locator("#side-peek [name='task_comment']");
  await reopened.waitFor();
  check("closing and reopening a Task restores its multiline draft",
    (await reopened.innerText()).includes("draft first")
    && (await reopened.innerText()).includes("draft second"));
  await reopened.click();
  await reopened.press("Enter");
  await page.waitForFunction((id) => window.__STATE__.calls.some((c) => c.cmd === "task_note"
    && c.args.task === id && c.args.text === "draft first\ndraft second"), taskId);
  check("Shift+Enter serializes as a newline and Enter submits the exact plain text", true);

  await reopened.fill("Question for @p");
  await listbox.waitFor();
  await reopened.press("Enter");
  await page.locator("#side-peek .mention-chip").waitFor();
  await reopened.press("Enter");
  await page.waitForFunction(([id, bot]) => window.__STATE__.calls.some((c) => c.cmd === "task_note"
    && c.args.task === id && c.args.text === "Question for @pi" && c.args.to?.includes(bot)), [taskId, piId]);
  check("atomic mentions serialize to Record text and extracted recipient IDs", true);

  await reopened.fill(Array.from({ length: 14 }, (_, index) => `line ${index + 1}`).join("\n"));
  const sizes = await reopened.evaluate((node) => ({
    client: node.clientHeight, scroll: node.scrollHeight,
  }));
  check("long drafts grow to the bounded editor height and then scroll internally",
    sizes.client <= 121 && sizes.scroll > sizes.client);
  await reopened.fill("");
  await page.evaluate((id) => window.__TAURI_INTERNALS__.invoke("task_update", {
    task: id, title: "Composer final title",
  }), taskId);
  await page.waitForTimeout(3300);
  check("an empty focused editor survives polling without losing focus",
    await reopened.evaluate((node) => node === document.activeElement && node.textContent === ""));
});

await runScenario("Bot Schedules modal lifecycle and Wake terminal", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);

  const schedulesBtn = page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: /^Schedules\s+\d+$/ });
  check("Bot header hides Schedules button while empty and tucks it in the Bot menu",
    await schedulesBtn.count() === 0);
  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Bot menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Schedules", exact: true }).click();
  const dialog = page.locator("#modal-host .modal-form");
  await dialog.waitFor();
  check("Bot Schedules modal opens empty with guidance copy",
    (await dialog.textContent()).includes("@pi · Schedules")
    && (await dialog.textContent()).includes("No standing schedules on @pi yet."));

  // Seed an existing schedule with prompt, precheck command, tail output, and a running terminal.
  const seeded = await page.evaluate(([did, bid]) => window.__MOCK__.seedWake(did, {
    text: "Nightly test patrol",
    schedule: { kind: "cron", cron: "0 2 * * *", tz: "UTC" },
    to: [bid],
    run: { command: ["scripts/check.sh", "--quick"] },
    when: "failure",
    worker: { command: ["pi"], prompt: "Investigate any failing integration test.", notify: "on_failure" },
    running: { occurrence: 4, name: "tr-wake-patrol", startedMs: Date.now() - 8000 },
    lastOutcome: { ending: "done", tail: "ok: 42 checks passed\n0 regressions" },
  }), [directId, botId]);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.locator(`#rail-bots .rail-bot-item[data-bot-id="${botId}"]`).click();
  await page.waitForFunction(() => document.querySelector("#workspace-view .bot-direct-page")?.textContent.includes("Schedules 1"));
  await schedulesBtn.click();
  await dialog.waitFor();

  const patrolCard = dialog.locator(".schedule-card").filter({ hasText: "Nightly test patrol" });
  await patrolCard.waitFor();
  check("existing schedule renders metadata and collapsed details",
    (await patrolCard.textContent()).includes(`e${seeded.seq}`)
    && (await patrolCard.textContent()).includes("Running")
    && !(await patrolCard.locator(".schedule-tail").isVisible()));
  await patrolCard.locator(".schedule-details > summary").click();
  check("expanding schedule details reveals precheck command, Worker prompt, and tail output",
    await patrolCard.locator(".schedule-tail").isVisible()
    && (await patrolCard.textContent()).includes("scripts/check.sh --quick")
    && (await patrolCard.textContent()).includes("Investigate any failing integration test.")
    && (await patrolCard.locator(".schedule-tail").textContent()).includes("42 checks passed"));

  // Create a new cron + isolated Worker schedule with precheck command.
  await dialog.getByRole("button", { name: "+ New schedule", exact: true }).click();
  await dialog.getByLabel("Schedule name").fill("Daily repository summary");
  await dialog.getByLabel("Cron expression").fill("30 9 * * 1-5");
  await dialog.getByLabel("Timezone").fill("Asia/Shanghai");
  await dialog.getByLabel("Worker prompt").fill("Summarize merged PRs and open blockers.");
  await dialog.locator("details.onboarding-advanced > summary").click();
  await dialog.getByLabel("Command", { exact: true }).fill("git status --short");
  await dialog.getByRole("button", { name: "Save schedule", exact: true }).click();

  const dailyCard = dialog.locator(".schedule-card").filter({ hasText: "Daily repository summary" });
  await dailyCard.waitFor();
  check("creating a cron/worker schedule invokes wake_create with full payload and shows it in the list",
    await page.evaluate(([did, bid]) => {
      const call = [...window.__STATE__.calls].reverse().find((c) => c.cmd === "wake_create");
      return call?.args?.project === did
        && call.args.text === "Daily repository summary"
        && call.args.cron === "30 9 * * 1-5"
        && call.args.tz === "Asia/Shanghai"
        && call.args.workerAgent === "pi"
        && call.args.workerPrompt === "Summarize merged PRs and open blockers."
        && call.args.notify === "on_failure"
        && call.args.to?.[0] === bid
        && JSON.stringify(call.args.run) === JSON.stringify(["git", "status", "--short"])
        && call.args.when === "failure"
        && typeof call.args.idempotencyKey === "string";
    }, [directId, botId])
    && (await dialog.locator(".schedule-card").count()) === 2);

  // Pause -> Resume -> Run now -> Cancel on the newly created schedule.
  await dailyCard.getByRole("button", { name: "Pause", exact: true }).click();
  await dailyCard.getByRole("button", { name: "Resume", exact: true }).waitFor();
  check("Pause invokes wake_pause and updates card state to Paused",
    (await dailyCard.locator(".schedule-status").textContent()) === "Paused"
    && await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "wake_pause")));

  await dailyCard.getByRole("button", { name: "Resume", exact: true }).click();
  await dailyCard.getByRole("button", { name: "Pause", exact: true }).waitFor();
  check("Resume invokes wake_resume and restores active status",
    await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "wake_resume")));

  await dailyCard.getByRole("button", { name: "Run now", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((c) => c.cmd === "wake_trigger"));
  check("Run now invokes wake_trigger", true);

  await dailyCard.getByRole("button", { name: "Cancel", exact: true }).click();
  await dailyCard.waitFor({ state: "detached" });
  check("Cancel invokes wake_cancel and removes the schedule from the list",
    await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "wake_cancel")));

  // Open live Wake terminal from the running patrol schedule.
  await patrolCard.getByRole("button", { name: "Open Wake terminal", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(([did, seq]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "attach_panel" && args.project === did && args.wake?.seq === seq && args.wake?.occurrence === 4), [directId, seeded.seq]);
  check("Wake terminal trigger closes the modal and attaches the live Wake terminal", true);
});

await runScenario("Bot Schedules modal falls back to installed Worker agent when defaultAgent is uninstalled", async (page) => {
  await openWorkspace(page);
  await page.locator("#add-bot-btn").click();
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");
  await page.waitForFunction(() => document.querySelector("#modal-host select[name='bot_agent']")?.value === "codex");
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#workspace-view .bot-direct-page");

  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Bot menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Schedules", exact: true }).click();
  const dialog = page.locator("#modal-host .modal-form");
  await dialog.waitFor();
  await dialog.getByRole("button", { name: "+ New schedule", exact: true }).click();
  const workerSelect = dialog.getByLabel("Worker Agent");
  check("BotSchedulesModal selects an installed Worker Agent when workerPolicy.defaultAgent is uninstalled",
    await page.evaluate(() => window.__STATE__.workerPolicy.defaultAgent === "pi")
    && (await workerSelect.inputValue()) === "codex");

  await dialog.getByLabel("Schedule name").fill("Codex fallback check");
  await dialog.getByLabel("Worker prompt").fill("Run fallback verification.");
  await dialog.getByRole("button", { name: "Save schedule", exact: true }).click();
  await dialog.locator(".schedule-card").filter({ hasText: "Codex fallback check" }).waitFor();
  check("submitting BotSchedulesModal sends the installed fallback workerAgent rather than uninstalled defaultAgent",
    await page.evaluate(() => {
      const call = [...window.__STATE__.calls].reverse().find((c) => c.cmd === "wake_create");
      return call?.args?.workerAgent === "codex";
    }));
}, { uninstalledAgents: ["pi"] });

await runScenario("Task Wait strip lifecycle, command wait, and ProjectWakes isolation", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Wait Board");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await createTask(page, "Await external vendor", "Wait for reply or verification script.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  // The Task menu keeps only Edit and Delete; waits are created through the CLI.
  const taskMenuBtn = page.locator("#side-peek").getByRole("button", { name: "Task menu", exact: true });
  await taskMenuBtn.click();
  check("Task menu keeps only Edit and Delete after wait creation moves to the CLI",
    await page.getByRole("menuitem", { name: "Edit title & criteria", exact: true }).isVisible()
    && await page.getByRole("menuitem", { name: "Delete Task", exact: true }).isVisible()
    && await page.getByRole("menuitem", { name: "Add wait…", exact: true }).count() === 0);
  await page.keyboard.press("Escape");
  check("Task Side Peek renders no inline wait form", await page.locator("#side-peek .task-wait-form").count() === 0);

  // Seed a Task-bound timer wait, as `wake create --task` would.
  const waitSeq = await page.evaluate(([pid, tid, bid]) => window.__MOCK__.seedWake(pid, {
    task: tid, text: "Check vendor email reply", to: [bid],
    schedule: { kind: "in", seconds: 1800 },
    nextRun: new Date(Date.now() + 1800_000).toISOString(),
  }).seq, [projectId, taskId, botId]);
  const waitStrip = page.locator("#side-peek .wait-strip");
  await waitStrip.waitFor();
  check("seeded timer wait renders the monochrome wait-strip with its Task binding",
    Number(await waitStrip.getAttribute("data-wake-seq")) === waitSeq
    && (await waitStrip.locator(".wait-strip-badge").textContent()) === "Waiting"
    && (await waitStrip.locator(".wait-strip-title").textContent()) === "Check vendor email reply"
    && (await waitStrip.textContent()).includes("Wakes @pi"));

  // The Task menu stays free of wait controls while the wait is active.
  await taskMenuBtn.click();
  check("Task menu still hides wait controls while a wait is active",
    await page.getByRole("menuitem", { name: "Add wait…", exact: true }).count() === 0);
  await page.keyboard.press("Escape");

  // Task-bound wake must NOT leak into Project Board's ProjectWakes section.
  check("Task-bound wake is hidden from Project Board ProjectWakes",
    await page.locator("#workspace-view .wake-group").count() === 0);
  // An unlinked Project-level wake still appears in ProjectWakes while the Task-bound wait stays hidden.
  await page.evaluate((pid) => window.__MOCK__.wake(pid, "Project-level nightly check"), projectId);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector("#workspace-view .wake-group");
  check("ProjectWakes renders only unlinked Project wakes and excludes Task-bound waits",
    await page.locator("#workspace-view .wake-row").count() === 1
    && (await page.locator("#workspace-view .wake-row").textContent()).includes("Project-level nightly check")
    && !(await page.locator("#workspace-view .wake-group").textContent()).includes("Check vendor email reply"));

  // Run now and live terminal (>_) on the active wait strip.
  await waitStrip.getByRole("button", { name: "Run now", exact: true }).click();
  await page.waitForFunction((seq) => window.__STATE__.calls.some((c) => c.cmd === "wake_trigger" && c.args.wakeSeq === seq), waitSeq);
  check("TaskWaitStrip Run now invokes wake_trigger for the bound wait", true);

  await page.evaluate(([pid, seq]) => window.__MOCK__.setWakeRunning(pid, seq, {
    occurrence: 2, name: "tr-wait-live", startedMs: Date.now() - 3000,
  }), [projectId, waitSeq]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  const waitTermBtn = waitStrip.getByRole("button", { name: "Open Wait terminal", exact: true });
  await waitTermBtn.waitFor();
  await waitTermBtn.click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(([pid, seq]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "attach_panel" && args.project === pid && args.wake?.seq === seq && args.wake?.occurrence === 2), [projectId, waitSeq]);
  check("TaskWaitStrip >_ button opens the live Wake terminal", true);
  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });

  // Cancel wait returns Task to in_progress; a seeded command wait still renders.
  await waitStrip.getByRole("button", { name: "Cancel wait", exact: true }).click();
  await waitStrip.waitFor({ state: "detached" });
  check("Cancel wait clears the wait strip and resumes the Task to in_progress",
    await page.evaluate(([seq, tid]) => window.__STATE__.calls.some((c) => c.cmd === "wake_cancel" && c.args.wakeSeq === seq)
      && window.__STATE__.tasks.find((t) => t.id === tid)?.status === "in_progress", [waitSeq, taskId]));

  // Seed a command wait and verify the strip renders its argv.
  await page.evaluate(([pid, tid, bid]) => window.__MOCK__.seedWake(pid, {
    task: tid, text: "Wait for verify script", to: [bid],
    schedule: { kind: "in", seconds: 1800 },
    run: { command: ["./scripts/verify.sh", "--fast"] },
  }), [projectId, taskId, botId]);
  await waitStrip.waitFor();
  check("command wait renders its argv in the wait-strip",
    (await waitStrip.textContent()).includes("./scripts/verify.sh --fast")
    && (await waitStrip.locator(".wait-strip-title").textContent()) === "Wait for verify script");
});

await runScenario("DESIGN.md layout invariants: 56px topbars, rail axis, responsive bounds", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Alignment Check");
  await createTask(page, "Verify visual grid", "Check 56px topbars and left rail axis.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  await page.evaluate((tid) => window.__TAURI_INTERNALS__.invoke("worker_spawn", {
    task: tid, agent: "pi", prompt: "Inspect alignment",
  }), taskId);
  await page.getByRole("tab", { name: /^Workers/ }).click();
  const workerTerm = page.locator("#side-peek .active-worker-row button[aria-label='Open Worker terminal']").first();
  await workerTerm.waitFor();
  await workerTerm.click();
  await page.waitForSelector("#drawer:not([hidden])");

  const alignment = await page.evaluate(() => {
    const f6 = document.querySelector("#workspace-view .f6-head")?.getBoundingClientRect();
    const peek = document.querySelector("#side-peek .peek-bar")?.getBoundingClientRect();
    const drawer = document.querySelector("#drawer .drawer-head")?.getBoundingClientRect();
    const railHead = document.querySelector(".rail-head");
    const railHeadPaddingTop = railHead ? parseFloat(getComputedStyle(railHead).paddingTop) : 0;
    const railProjectsGroup = document.querySelector("#rail-scroll .rail-group")?.getBoundingClientRect();
    const railBotsSection = document.querySelector("#rail-scroll .rail-bots-section");
    const railBotsRect = railBotsSection?.getBoundingClientRect();
    const railBotsMarginTop = railBotsSection ? getComputedStyle(railBotsSection).marginTop : "";
    const railBrand = document.querySelector(".rail-brand")?.getBoundingClientRect();
    const railHomeIcon = document.querySelector("#workspace-home-button .rail-item-title")?.getBoundingClientRect();
    const railSections = [...document.querySelectorAll(".rail-section")].map((n) => n.getBoundingClientRect().left);
    const railProjectTitle = document.querySelector("#rail-projects .rail-item-title")?.getBoundingClientRect();
    const railBotDot = document.querySelector("#rail-bots .rail-bot-item .live-dot")?.getBoundingClientRect();
    const settingsIcon = document.querySelector("#workspace-settings-button svg")?.getBoundingClientRect();
    const glyph = document.querySelector(".task-row .task-row-glyph");
    const glyphStyle = glyph ? getComputedStyle(glyph) : null;
    const glyphRect = glyph?.getBoundingClientRect();
    return {
      heights: [f6?.height, peek?.height, drawer?.height],
      bottoms: [f6?.bottom, peek?.bottom, drawer?.bottom],
      railHeadPaddingTop,
      railSectionGap: railProjectsGroup && railBotsRect ? railBotsRect.top - railProjectsGroup.bottom : 999,
      railBotsMarginTop,
      railBrandLeft: railBrand?.left,
      railHomeLeft: railHomeIcon?.left,
      railSections,
      railProjectLeft: railProjectTitle?.left,
      railBotLeft: railBotDot?.left,
      settingsLeft: settingsIcon?.left,
      boardColumnsCount: document.querySelectorAll(".task-board-columns").length,
      glyphBg: glyphStyle?.backgroundColor,
      glyphWidth: glyphRect?.width,
      nonNeedsRowStateCount: document.querySelectorAll(".task-row .task-row-state").length,
    };
  });
  check("split-pane topbars lock to 56px with a continuous bottom hairline",
    alignment.heights.every((h) => typeof h === "number" && Math.abs(h - 56) <= 1)
    && Math.abs(alignment.bottoms[0] - alignment.bottoms[1]) <= 1
    && Math.abs(alignment.bottoms[1] - alignment.bottoms[2]) <= 1,
    JSON.stringify(alignment));
  check("left rail has 40px top clearance, uniform PROJECTS/BOTS rhythm, and 20px left axis",
    alignment.railHeadPaddingTop >= 40
    && alignment.railSectionGap >= 0 && alignment.railSectionGap <= 40
    && typeof alignment.railBrandLeft === "number"
    && Math.abs(alignment.railBrandLeft - 20) <= 2
    && alignment.railSections.length >= 2
    && [alignment.railHomeLeft, ...alignment.railSections, alignment.railProjectLeft, alignment.railBotLeft, alignment.settingsLeft]
      .every((left) => typeof left === "number" && Math.abs(left - alignment.railBrandLeft) <= 2),
    JSON.stringify(alignment));
  check("decluttered Project Board omits redundant column header, circular glyph well, and repeated status text",
    alignment.boardColumnsCount === 0
    && alignment.glyphBg === "rgba(0, 0, 0, 0)"
    && typeof alignment.glyphWidth === "number" && alignment.glyphWidth <= 20
    && alignment.nonNeedsRowStateCount === 0,
    JSON.stringify(alignment));

  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });

  // Zero horizontal overflow across desktop widths 760px..1920px on Project Board + Side Peek and Bot Direct Chat.
  for (const width of [760, 980, 1024, 1280, 1440, 1920]) {
    await page.setViewportSize({ width, height: 820 });
    await page.waitForTimeout(100);
    const ok = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px Project Board + Task Peek has zero horizontal overflow`, ok);
  }
  await page.locator("#side-peek .peek-bar button[aria-label='Close Task']").click();
  await page.waitForSelector("#side-peek", { state: "hidden" });
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await page.evaluate(async ([did, bid]) => {
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: did, as: bid, text: "First reply aligned at canvas left" });
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: did, as: bid, text: "Second reply for minimap alignment check" });
  }, [directId, botId]);
  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector("#workspace-view .bot-direct-page .thread-minimap");
  const minimapLayout = await page.evaluate(() => {
    const title = document.querySelector("#workspace-view .room-title")?.getBoundingClientRect();
    const record = document.querySelector("#workspace-view .record-card:not(.is-owner)")?.getBoundingClientRect();
    const records = document.querySelector("#workspace-view .thread-records")?.getBoundingClientRect();
    const minimap = document.querySelector("#workspace-view .thread-minimap")?.getBoundingClientRect();
    return { titleLeft: title?.left, recordLeft: record?.left, recordsRight: records?.right, minimapLeft: minimap?.left };
  });
  check("Bot Direct Chat places minimap on the right and flush-aligns messages with the header",
    typeof minimapLayout.minimapLeft === "number"
    && typeof minimapLayout.recordLeft === "number"
    && minimapLayout.minimapLeft > minimapLayout.recordLeft + 100
    && Math.abs(minimapLayout.recordLeft - minimapLayout.titleLeft) <= 2,
    JSON.stringify(minimapLayout));
  for (const width of [760, 1024, 1280, 1920]) {
    await page.setViewportSize({ width, height: 820 });
    await page.waitForTimeout(100);
    const ok = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px Bot Direct Chat has zero horizontal overflow`, ok);
  }
  await page.locator("#workspace-home-button").click();
  await page.waitForSelector("#workspace-view .home-workspace .f6-head");
  const homeHeadHeight = await page.evaluate(() => document.querySelector("#workspace-view .home-workspace .f6-head")?.getBoundingClientRect().height);
  check("Home header locks to 56px", typeof homeHeadHeight === "number" && Math.abs(homeHeadHeight - 56) <= 1, String(homeHeadHeight));
  for (const width of [760, 1024, 1280, 1440, 1920]) {
    await page.setViewportSize({ width, height: 820 });
    await page.waitForTimeout(100);
    const ok = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px Home overview has zero horizontal overflow`, ok);
  }
}, { viewport: { width: 1440, height: 820 }, colorScheme: "dark" });

await runScenario("Task Side-Thread UI: botSessions strip and task terminal", async (page) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Side Threads");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await createTask(page, "Isolated side-thread task", "Verify task-scoped Bot session controls.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  // Assign @pi; while cold/idle, no task-bot-sessions strip clutters the Task Side Peek.
  await page.locator("#side-peek .assignee-picker > summary").click();
  await page.locator("#side-peek .assignee-menu").getByRole("button", { name: "Assign @pi", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 1);
  check("cold Task Bot session keeps Task Side Peek uncluttered",
    await page.locator("#side-peek .task-bot-sessions").count() === 0);

  // Live working Task side-thread appears in .task-bot-sessions with terminal trigger.
  await page.evaluate(([tid, bid]) => window.__MOCK__.setTaskSession(tid, bid, {
    live: true, status: "working", activity: "Running isolated tests", unread: 0, attention: "",
  }), [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  const botRow = page.locator(`#side-peek .task-bot-row[data-task-bot="${botId}"]`);
  await botRow.waitFor();
  check("live Task side-thread renders in TaskBotThreads with status and terminal trigger",
    (await botRow.textContent()).includes("@pi")
    && (await botRow.textContent()).includes("Working · Running isolated tests")
    && await botRow.getByRole("button", { name: "Open @pi task terminal", exact: true }).isVisible());

  // Clicking >_ attaches the exact { task, bot } terminal target.
  await botRow.getByRole("button", { name: "Open @pi task terminal", exact: true }).click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(([tid, bid]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "attach_panel" && args.task === tid && args.bot === bid && !args.project && !args.worker), [taskId, botId]);
  check("Task Bot terminal trigger opens the { task, bot } side-thread terminal", true);
  check("Task Bot terminal drawer keeps no restart action in its top bar",
    await page.locator("#drawer-stop").count() === 0 && await page.locator("#drawer-restart").count() === 0);
  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });

  // Blocked / attention Task side-thread raises amber is-needs strip with Open terminal and Restart.
  await page.evaluate(([tid, bid]) => window.__MOCK__.setTaskSession(tid, bid, {
    live: true, status: "blocked", activity: "Waiting on approval", unread: 1, attention: "Needs approval",
  }), [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector(`#side-peek .task-bot-row.is-needs[data-task-bot="${botId}"]`);
  check("blocked Task side-thread shows needs-you styling with Open terminal and Restart",
    await botRow.getByRole("button", { name: "Open @pi task terminal", exact: true }).isVisible()
    && await botRow.getByRole("button", { name: "Restart", exact: true }).isVisible());

  const taskBotRestartsBefore = await page.evaluate(([tid, bid]) =>
    window.__STATE__.calls.filter(({ cmd, args }) => cmd === "task_bot_restart" && args.task === tid && args.bot === bid && args.confirm === true).length,
  [taskId, botId]);
  await botRow.getByRole("button", { name: "Restart", exact: true }).click();
  await page.waitForFunction(([tid, bid, before]) => window.__STATE__.calls.filter(({ cmd, args }) =>
    cmd === "task_bot_restart" && args.task === tid && args.bot === bid && args.confirm === true).length > before, [taskId, botId, taskBotRestartsBefore]);
  check("Restart button on TaskBotThreads invokes confirmed task_bot_restart", true);

  // Task ⋯ menu keeps Edit and Delete only; session recovery stays on TaskBotThreads.
  const taskMenuBtn = page.locator("#side-peek").getByRole("button", { name: "Task menu", exact: true });
  await taskMenuBtn.click();
  check("Task menu keeps only Edit and Delete",
    await page.getByRole("menuitem", { name: "Edit title & criteria", exact: true }).isVisible()
    && await page.getByRole("menuitem", { name: "Delete Task", exact: true }).isVisible()
    && await page.getByRole("menuitem", { name: "Open Bot terminal", exact: true }).count() === 0
    && await page.getByRole("menuitem", { name: "New task session", exact: true }).count() === 0
    && await page.getByRole("menuitem", { name: "Restart task session", exact: true }).count() === 0);
  await page.keyboard.press("Escape");
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

await runScenario("Task Workspace property and Settings worktree prompt toggle", async (page) => {
  await openWorkspace(page);
  await createZeroBotProject(page, "Workspace Ops");
  await createTask(page, "Track worktree", "Bind worktree as Task workspace.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  check("default auto Task workspace stays hidden until explicitly configured",
    await page.locator("#side-peek .task-workspace-strip").count() === 0);

  await page.locator("#side-peek").getByRole("button", { name: "Task menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Set workspace…", exact: true }).click();
  const wsInput = page.locator('#side-peek input[name="workspace"]');
  await wsInput.fill("/Users/dev/repo/wt/demo");
  await page.locator("#side-peek").getByRole("button", { name: "Save workspace", exact: true }).click();
  await page.waitForFunction((tid) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "task_update" && args.task === tid && args.workspace === "/Users/dev/repo/wt/demo"), taskId);
  const wsStrip = page.locator("#side-peek .task-workspace-strip");
  await wsStrip.waitFor();
  check("bound worktree workspace renders compact path and branch badge",
    (await wsStrip.textContent()).includes("wt/demo")
    && await wsStrip.locator(".task-workspace-badge.is-branch").isVisible());

  // Settings checkbox persists worktreePrompt on workerPolicy.
  await page.locator("#workspace-settings-button").click();
  await page.waitForSelector("#workspace-view .workspace-settings h1");
  const worktreeToggle = page.locator('input[name="worker_worktree_prompt"]');
  await worktreeToggle.waitFor();
  check("worktree prompt checkbox starts unchecked", !(await worktreeToggle.isChecked()));
  await worktreeToggle.check();
  await page.getByRole("button", { name: "Save Worker access", exact: true }).click();
  await page.waitForFunction(() => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "worker_policy_update" && args.policy?.worktreePrompt === true));
  check("saving Settings persists worktreePrompt=true on workerPolicy", true);
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

await runScenario("Home page: Needs you triage, Running pulse, Recently delivered, and Side Peek", async (page) => {
  await openWorkspace(page);
  await page.evaluate(async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const bot = await invoke("bot_create", { name: "Lead", command: ["pi"] });
    const alpha = await invoke("project_create", { title: "Alpha", bots: [bot.id] });
    const beta = await invoke("project_create", { title: "Beta", bots: [bot.id] });
    const askTask = await invoke("task_create", { project: alpha.id, title: "Approve release" });
    const runTask = await invoke("task_create", { project: beta.id, title: "Run integration suite" });
    const doneTask = await invoke("task_create", { project: alpha.id, title: "Shipped patch" });
    await invoke("task_status", { task: doneTask.id, set: "delivered", text: "Verified green" });
    window.__MOCK__.taskAsk(askTask.id, "Ship v0.4.0 now?", ["Ship it", "Hold"], bot.id);
    window.__MOCK__.ask(bot.directProjectId, "Confirm rollout window?", ["Tonight", "Tomorrow"]);
    const worker = await invoke("worker_spawn", { task: runTask.id, agent: "pi", prompt: "Run integration suite" });
    const wake = window.__MOCK__.seedWake(alpha.id, { text: "Nightly check", worker: { command: ["pi"], prompt: "check", notify: "on_failure" } });
    window.__MOCK__.setWakeRunning(alpha.id, wake.seq, { occurrence: 0, name: "tr-w-1", startedMs: Date.now() - 30_000 });
    window.__STATE__.homeFixture = { botId: bot.id, directId: bot.directProjectId, alphaId: alpha.id, askTaskId: askTask.id, runTaskId: runTask.id, workerId: worker.id, wakeSeq: wake.seq };
  });

  await page.locator("#workspace-home-button").click();
  await page.waitForSelector("#workspace-view .home-workspace");
  check("Home rail item marks active page with Needs-you badge count 2",
    (await page.locator("#workspace-home-button").getAttribute("aria-current")) === "page"
    && (await page.locator("#workspace-home-button .rail-count-warn").textContent()) === "2");
  check("Home renders open Needs you (2), open Running (2), and collapsed Recently delivered (1)",
    (await page.locator(".home-group-needs > summary").textContent()).includes("Needs you 2")
    && (await page.locator(".home-group-needs").getAttribute("open")) !== null
    && (await page.locator(".home-group-running > summary").textContent()).includes("Running 2")
    && (await page.locator(".home-group-running").getAttribute("open")) !== null
    && (await page.locator(".home-group-delivered > summary").textContent()).includes("Recently delivered 1")
    && (await page.locator(".home-group-delivered").getAttribute("open")) === null);

  const fixture = await page.evaluate(() => window.__STATE__.homeFixture);
  await page.locator(`.home-group-needs .task-row[data-task-id="${fixture.askTaskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("clicking Needs-you Task from Home opens Side Peek while staying on Home",
    (await page.locator("#workspace-home-button").getAttribute("aria-current")) === "page"
    && (await page.locator("#side-peek .peek-title").textContent()).includes("Approve release"));

  await page.locator("#side-peek .decision-card input[type='radio']").first().check();
  await page.locator("#side-peek .decision-card button[type='submit']").click();
  await page.waitForFunction(() => document.querySelector("#workspace-home-button .rail-count-warn")?.textContent === "1");
  check("answering Task Decision clears it from Needs you and updates Home rail badge to 1",
    (await page.locator(".home-group-needs > summary").textContent()).includes("Needs you 1"));
  await page.locator('#side-peek [aria-label="Close Task"]').click();
  await page.waitForSelector("#side-peek", { state: "hidden" });

  await page.locator(`.home-group-needs .home-action-row[data-home-bot-id="${fixture.botId}"] .home-row-trigger`).click();
  await page.waitForSelector("#workspace-view .bot-direct-page");
  await page.locator("#workspace-view .ask-option").first().click();
  await page.waitForFunction(() => document.querySelectorAll("#workspace-view .ask-card").length === 0);

  await page.evaluate((f) => {
    window.__MOCK__.settleWorker(f.workerId, "done", "", "All tests passed");
    window.__MOCK__.setWakeRunning(f.alphaId, f.wakeSeq, null);
  }, fixture);
  await page.locator("#workspace-home-button").click();
  await page.waitForSelector("#workspace-view .home-workspace .empty-panel");
  check("clearing all Needs you and Running shows All clear and expands Recently delivered",
    (await page.locator("#workspace-view .home-workspace").textContent()).includes("All clear")
    && (await page.locator(".home-group-delivered").getAttribute("open")) !== null);
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

server.close();
if (scenarioFilter && ranScenarios === 0) {
  console.error(`\nNo scenarios matched TEAROOM_BROWSER_FILTER=${JSON.stringify(scenarioFilter)}. Available:\n- ${seenScenarios.join("\n- ")}`);
  process.exit(1);
}
if (failures.length) { console.error(`\nFailed ${failures.length} scenario(s):\n${failures.join("\n")}`); process.exit(1); }
console.log("\nAll decoupled desktop Format-6 browser checks passed.");
