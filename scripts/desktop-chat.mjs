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
const scenarios = [];
let passedChecks = 0;
const scenarioFilter = (process.env.TEAROOM_BROWSER_FILTER || "").trim().toLowerCase();
const traceEnabled = Boolean(process.env.TEAROOM_TRACE);
const startedAt = Date.now();
const mod = platform() === "darwin" ? "Meta" : "Control";

const scenario = (name, body, options = {}) => scenarios.push({ name, body, options });
const field = (page, ...sel) => page.locator(sel.join(", ")).first();
const button = (page, names) => page.getByRole("button", { name: names instanceof RegExp ? names : new RegExp(`^(?:${names.join("|")})$`, "i") }).first();

async function runScenario(browser, { name, body, options = {} }) {
  const logs = [];
  const check = (label, cond, detail = "") => {
    assert.ok(cond, `${label}${detail ? ` — ${detail}` : ""}`);
    logs.push(`PASS ${label}`);
  };
  const context = await browser.newContext({
    viewport: options.viewport || { width: 1280, height: 820 },
    colorScheme: options.colorScheme || "dark",
    reducedMotion: options.reducedMotion ? "reduce" : "no-preference",
  });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  if (traceEnabled) await context.tracing.start({ screenshots: true, snapshots: true });
  const errors = [];
  const debug = Boolean(process.env.TEAROOM_DEBUG);
  await context.addInitScript(() => {
    window.addEventListener("unhandledrejection", (e) => console.error("UNHANDLED", String(e.reason?.stack || e.reason)));
  });
  if (!options.browserSession) await context.addInitScript((uninstalledAgents) => {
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
      workerPolicy: { defaultAgent: "pi", priority: ["pi"], allowCustomCommand: false, agents: { pi: { allowed: true, model: null } } },
      // One outstanding invitation can coexist with authorized devices.
      // suppressConnected lets a test hold the renderer's status stale until cancel.
      remote: { origin: null, connected: false, suppressConnected: false },
      remoteHosts: [],
      remoteStores: new Map(),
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
        const makeThread = (pid, title, kind, created) => {
          const key = `${pid}:${b.id}`;
          const panel = state.panels.get(key);
          const proj = project(pid);
          const openAsks = proj?.openAsks || [];
          const unread = proj?.attention?.botId === b.id ? 1 : 0;
          const attention = proj?.attention?.botId === b.id ? "Knock retries exhausted" : "";
          const recs = records("project", pid);
          return {
            id: pid, title, kind, live: Boolean(panel?.live ?? panel),
            status: panel ? { state: panel.state } : null, activity: panel?.activity ?? null,
            unread, attention, openAskCount: openAsks.length, recordCount: recs.length, created,
          };
        };
        const mainThread = makeThread(b.directProjectId, "Main", "main", b.created || "");
        const sideThreads = state.projects
          .filter((p) => p.sideBotId === b.id)
          .map((p) => makeThread(p.id, p.title, "side", p.created || ""));
        const threads = [mainThread, ...sideThreads];
        const openAsks = [b.directProjectId, ...sideThreads.map((t) => t.id)]
          .flatMap((pid) => project(pid)?.openAsks || []);
        const key = `${b.directProjectId}:${b.id}`;
        const panel = state.panels.get(key);
        return {
          ...b,
          threads,
          status: panel ? { state: panel.state } : null,
          openAskCount: openAsks.length,
          openAsks,
          unread: threads.reduce((sum, t) => sum + t.unread, 0),
          attention: threads.find((t) => t.attention)?.attention || "",
          activeCount: state.workers.filter((w) => w.caller_bot_id === b.id && w.state === "running").length,
        };
      }),
      projects: state.projects.filter((p) => !p.directBotId && !p.sideBotId).map((p) => { syncProject(p); return { ...p, tasks: projectTasks(p.id).map((t) => ({ ...t, workers: taskWorkers(t.id) })), bots: [...p.bots] }; }),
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
      const botSessions = item.assignees.map((botId) => {
        const directId = bot(botId)?.directProjectId;
        const seeded = sessionMap.get(botId);
        const panelKey = directId ? `${directId}:${botId}` : `task:${id}:${botId}`;
        const panelInfo = state.panels.get(panelKey);
        return {
          bot: botId,
          panel: seeded?.panel ?? panelKey,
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
      setRemoteHost(summary, store) {
        state.remoteHosts = [...state.remoteHosts.filter((h) => h.workspaceId !== summary.workspaceId), summary];
        state.remoteStores.set(summary.workspaceId, store);
      },
      setRemoteHostError(workspaceId, error) {
        const store = state.remoteStores.get(workspaceId);
        if (store) store.error = error;
      },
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
        if (command === "host_list") return state.remoteHosts;
        if (command === "host_pair") {
          const store = state.remoteStores.get("ws-devbox");
          if (!store) throw new Error("No fixture remote host registered.");
          const summary = {
            workspaceId: "ws-devbox",
            label: args.label || "Devbox",
            origin: "http://100.64.0.2:7761",
            deviceId: "dev-1",
            pairedAt: now(),
          };
          state.remoteHosts = [...state.remoteHosts.filter((h) => h.workspaceId !== summary.workspaceId), summary];
          return summary;
        }
        if (command === "host_remove") {
          state.remoteHosts = state.remoteHosts.filter((h) => h.workspaceId !== args.workspaceId);
          state.remoteStores.delete(args.workspaceId);
          return;
        }
        if (command === "host_check") {
          const store = state.remoteStores.get(args.workspaceId);
          if (!store) return { workspaceId: args.workspaceId, status: "offline", error: "Unknown host" };
          if (store.error) return { workspaceId: args.workspaceId, status: "offline", error: store.error };
          return { workspaceId: args.workspaceId, status: "online", observedWorkspaceId: args.workspaceId };
        }
        if (command === "host_rpc") {
          const store = state.remoteStores.get(args.workspaceId);
          if (!store) throw new Error(`Unknown remote server \`${args.workspaceId}\`.`);
          if (store.error) throw new Error(store.error);
          const sub = args.command;
          const a = args.args || {};
          if (sub === "workspace_snapshot") return store.snapshot;
          if (sub === "available_agents") return { agents: store.agents || [] };
          if (sub === "project_detail") {
            const p = store.snapshot.projects.find((x) => x.id === a.project)
              || store.directProjects?.find((x) => x.id === a.project);
            return p ? { ...p, botSessions: p.botSessions || [], openAsks: p.openAsks || [], openWakes: p.openWakes || [], queuedMessages: [] } : null;
          }
          if (sub === "project_records") return { records: store.projectRecords?.[a.project] || [] };
          if (sub === "task_detail") {
            const t = store.snapshot.projects.flatMap((p) => p.tasks).find((x) => x.id === a.task);
            return t ? { ...t, project_id: t.projectId, files: [], botSessions: [], queuedMessages: [] } : null;
          }
          if (sub === "task_records") return { records: store.taskRecords?.[a.task] || [] };
          if (sub === "worker_list") return { workers: [] };
          if (sub === "project_create") {
            const id = `rproj-${store.snapshot.projects.length + 1}`;
            const proj = {
              id, number: store.snapshot.projects.length + 1, title: a.title, description: a.description || "",
              bots: [], created: now(), projectDir: `/srv/${id}`, filesDir: `/srv/${id}/files`,
              needsYou: [], joinRecipe: "", tasks: [],
              counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 },
            };
            store.snapshot.projects.push(proj);
            return { id };
          }
          if (sub === "task_create") {
            const p = store.snapshot.projects.find((x) => x.id === a.project);
            const id = `rtask-${(p?.tasks.length || 0) + 10}`;
            const t = {
              id, number: (p?.tasks.length || 0) + 10, projectId: a.project, title: a.title, description: a.description || "",
              status: "todo", statusNote: null, tags: [], assignees: [], openAsks: [], created: now(), updated: now(),
              filesDir: `/srv/tasks/${id}/files`, joinRecipe: "", workers: { active: 0, settled: 0 }, latestActivity: null, needsYou: [],
            };
            p?.tasks.push(t);
            return { id };
          }
          if (sub === "bot_create") {
            const id = `rbot-${store.snapshot.bots.length + 1}`;
            const directProjectId = `rdirect-${id}`;
            store.snapshot.bots.push({
              id, name: a.name, command: a.command, directProjectId, home: `/srv/bots/${id}`,
              purpose: a.soul || "", openAskCount: 0, unread: 0, attention: "", status: "idle", activeCount: 0,
            });
            store.directProjects ||= [];
            store.directProjects.push({ id: directProjectId, number: 0, title: a.name, bots: [id], tasks: [], needsYou: [], counts: {} });
            return { id };
          }
          return {};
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
        if (command === "bot_thread_create") {
          const b = bot(args.bot);
          const existing = state.projects.filter((p) => p.sideBotId === b.id);
          let n = existing.length + 1;
          while (existing.some((p) => p.title === `Side ${n}`)) n += 1;
          const title = (args.title || "").trim() || `Side ${n}`;
          const id = `side-${b.id}-${state.nextProject++}`;
          const item = { id, number: 0, title, bots: [b.id], sideBotId: b.id, side_bot_id: b.id, created: now(), tasks: [], counts: {}, needsYou: [], projectNeeds: [], openAsks: [], openWakes: [], attention: null };
          state.projects.push(item);
          records("project", id);
          return item;
        }
        if (command === "bot_thread_close") {
          if (args.confirm !== true) throw new Error("confirmation is required");
          const item = project(args.project);
          if (!item?.sideBotId) throw new Error("not a Bot side session");
          state.projects = state.projects.filter((p) => p.id !== args.project);
          state.projectRecords.delete(`project:${args.project}`);
          return { id: args.project, bot: item.sideBotId, closed: true, deleted: true };
        }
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
          if (args.description !== undefined) item.description = args.description;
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
        if (command === "project_compact") return {
          project: args.project, bot: args.bot, panel: `${args.project}:${args.bot}`, address: "t1",
          command: args.text ? `/compact ${args.text}` : "/compact", sent: true, started: false,
        };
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
          if (assigned.length || (args.handoff && args.assignBots?.length)) {
            const payload = { type: "task_updated", assigned };
            if (args.handoff && args.assignBots?.length) {
              payload.handoff = args.assignBots;
              payload.woke = args.assignBots;
            }
            const record = addRecord("task", item.id, "owner", payload);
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
          const connected = state.remote.connected && !state.remote.suppressConnected;
          const labels = connected ? (state.remote.tablet ? ["Phone", "Tablet"] : ["Phone"]) : [];
          const devices = labels.map((label, index) => ({
            label, id: `device-${index}`, pairedAt: 1797724800, expiresAt: 1800316800,
          }));
          return { origin: state.remote.origin, connected, active: Boolean(state.remote.origin),
            invitePending: Boolean(state.remote.pending), deviceCount: devices.length, devices };
        }
        if (command === "remote_revoke") {
          if (args.deviceId !== "device-1") throw new Error("Wrong device");
          state.remote.tablet = false;
          return;
        }
        if (command === "remote_start") {
          state.remote.origin = args.origin || state.remote.origin || "http://127.0.0.1:7761";
          state.remote.pending = true;
          state.remote.suppressConnected = false;
          return {
            url: `${state.remote.origin}/#invite=mock-invite`,
            qr: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/veUAAAAASUVORK5CYII=",
            expiresIn: 120,
          };
        }
        if (command === "remote_cancel") {
          state.remote.pending = false;
          if (!state.remote.connected) state.remote.origin = null;
          // RemoteState::cancel drops a pending invite but returns early when a
          // session is already connected, so the session survives.
          state.remote.suppressConnected = false;
          return;
        }
        if (command === "remote_stop") {
          state.remote.pending = false;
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
    await body(page, check);
    check(`${name}: zero page errors`, errors.length === 0, errors.join("; "));
    passedChecks += logs.length;
    console.log(logs.join("\n"));
    if (traceEnabled) await context.tracing.stop().catch(() => {});
  } catch (err) {
    if (logs.length) console.log(logs.join("\n"));
    failures.push(`${name}: ${err.message}`); console.error(`FAIL ${name}: ${err.message}`);
    const artifactDir = join(here, "..", "target", "browser-tests");
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80) || "scenario";
    await mkdir(artifactDir, { recursive: true }).catch(() => {});
    await page.screenshot({ path: join(artifactDir, `${slug}.png`), fullPage: true }).catch(() => {});
    if (traceEnabled) await context.tracing.stop({ path: join(artifactDir, `${slug}.zip`) }).catch(() => {});
    if (debug) console.log("   visible:", (await page.locator("body").innerText().catch(() => "")).slice(0, 800));
  } finally { await context.close(); }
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
  await page.locator('#workspace-view .f6-head').getByRole("button", { name: "+ New Task", exact: true }).click();
  await page.waitForSelector("#task-composer");
  await field(page, "#task-composer input[name='title']").fill(title);
  if (description) await field(page, "#task-composer textarea[name='description']").fill(description);
  await page.getByRole("button", { name: "Create Task", exact: true }).click();
  await page.waitForSelector("#side-peek:not([hidden])");
}

scenario("Projects, Bot Direct Chat, attachments, and Task Workers", async (page, check) => {
  await openWorkspace(page);
  check("fresh workspace offers both New Project and New Bot without forcing Bot first",
    (await page.locator(".workspace-empty").textContent()).includes("New Project")
    && (await page.locator(".workspace-empty").textContent()).includes("New Bot"));

  await createZeroBotProject(page, "Alpha");
  check("Project opens pure Task board without Chat tab or Bot header pills",
    await page.locator("#workspace-view .view-switch").count() === 0
    && await page.locator("#workspace-view .bot-trigger").count() === 0
    && await page.locator("#workspace-view .task-board").count() === 1);

  await createBotViaRail(page, "GLM-5.3");
  check("creating a Bot opens its Direct Chat with model badge and puts it in lower rail",
    (await page.locator("#workspace-view .bot-model-badge").textContent()).includes("Pi · GLM-5.3")
    && (await page.locator("#rail-bots .rail-bot-item").getAttribute("title")).includes("GLM-5.3")
    && await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Bot menu", exact: true }).isVisible());

  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Bot menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
  await page.waitForSelector("#modal-host:not([hidden]) .bot-settings-modal");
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
  await page.locator("#workspace-view .bot-direct-page").getByRole("button", { name: "Bot menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Settings", exact: true }).click();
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
    && await activeBar.getByRole("button", { name: /^Open .* worker terminal$/ }).isVisible()
    && await activeBar.getByRole("button", { name: "Stop", exact: true }).isVisible());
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
  const pendingRow = page.locator(`#side-peek .active-worker-row[data-worker-id="${pendingWorker.id}"]`);
  await pendingRow.waitFor();
  check("cold pending Worker renders its prompt from the spawn Record without a start time",
    (await pendingRow.textContent()).includes("Cold queued prompt first line")
    && (await pendingRow.locator(".worker-duration").count()) === 0);
  await page.evaluate((panelKey) => window.__MOCK__.setPanel(panelKey, "working", "", true, "Read wakes.rs"), wireRow.panel);
  await page.waitForFunction(() => document.querySelector("#side-peek .worker-list .active-worker-row .activity-stream-current")?.textContent === "Read wakes.rs");
  check("active Worker keeps static goal on line 1 and live panelActivity on line 2 with seq anchor",
    (await activeBar.first().locator(".active-worker-goal").textContent()).includes("Verify the current change")
    && (await activeBar.first().locator(".activity-stream-current").textContent()) === "Read wakes.rs"
    && /^e\d+$/.test((await activeBar.first().locator(".worker-meta-seq").textContent()) || ""));
  const questionSeq = await page.evaluate(([id]) => window.__MOCK__.ask(id, "Which task should we ship first?"), [directId]);
  const needItem = page.locator("#rail-needs .rail-need-item");
  await needItem.waitFor();
  check("single-host Needs you and Bot rail surface unanswered Direct Chat questions",
    (await needItem.getAttribute("aria-label") || "").includes("Needs your answer")
    && await page.locator(`#rail-bots .rail-bot-item[data-bot-id="${botId}"] .live-dot.is-needs`).isVisible());
  const pending = page.getByRole("region", { name: "Needs your answer" });
  await pending.waitFor();
  const chat = page.locator(".thread-records");
  await page.locator('#side-peek [aria-label="Close Task"]').click();
  await page.waitForSelector("#side-peek", { state: "hidden" });
  const replyInput = pending.getByRole("textbox", { name: "Custom decision reply" });
  await replyInput.fill("Ship the first task.");
  await pending.getByRole("button", { name: "Send reply", exact: true }).click();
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
  await page.getByRole("button", { name: "Preview diagram.png", exact: true }).click();
  await page.locator(".preview-lightbox").getByRole("img", { name: "diagram.png" }).waitFor();
  await page.keyboard.press("Escape");
  await page.waitForSelector(".preview-lightbox", { state: "detached" });
  check("Escape closes the image lightbox without leaving the conversation",
    await page.locator("#workspace-view .bot-direct-page").isVisible());
  const reply = page.getByRole("textbox", { name: "Direct message" });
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
    for (let index = 1; index <= 30; index += 1) {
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
  await lastComment.getByRole("button", { name: "#2", exact: true }).click();
  await peek.getByRole("heading", { name: "Follow-up task" }).waitFor();
  await peek.getByRole("button", { name: "Close Task" }).click();

  const jump = page.getByRole("navigation", { name: "Conversation turns" });
  const dots = jump.locator(".minimap-dots");
  await chat.getByText("Timeline example 30", { exact: true }).waitFor();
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

  await message.getByRole("button", { name: "#1", exact: true }).click();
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

scenario("Task assignees, Decisions, Timeline, Workspace, and Delivery", async (page, check) => {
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

  // Default auto workspace stays hidden until explicitly set to a worktree path.
  check("default auto Task workspace stays hidden until explicitly configured",
    await page.locator("#side-peek .task-workspace-strip").count() === 0);
  await page.locator("#side-peek").getByRole("button", { name: "Task menu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Set workspace…", exact: true }).click();
  await page.locator('#side-peek input[name="workspace"]').fill("/Users/dev/repo/wt/demo");
  await page.locator("#side-peek").getByRole("button", { name: "Save workspace", exact: true }).click();
  await page.waitForFunction((tid) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "task_update" && args.task === tid && args.workspace === "/Users/dev/repo/wt/demo"), taskId);
  const wsStrip = page.locator("#side-peek .task-workspace-strip");
  await wsStrip.waitFor();
  check("bound worktree workspace renders compact path and branch badge",
    (await wsStrip.textContent()).includes("wt/demo")
    && await wsStrip.locator(".task-workspace-badge.is-branch").isVisible());

  // Assign both Bots via inline '+' popover
  await page.locator("#side-peek .assignee-add").click();
  await page.locator(".assignee-menu").getByRole("menuitem", { name: "@pi", exact: true }).click();
  await page.locator(".assignee-menu").waitFor({ state: "detached" });
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 1);
  await page.locator("#side-peek .assignee-add").click();
  await page.locator(".assignee-menu").getByRole("menuitem", { name: "@reviewer", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 2);
  check("Inline assignee menu assigns Bots without triggering handoff",
    await page.evaluate(() => window.__STATE__.calls.filter((c) => c.cmd === "task_update" && c.args.assignBots).map((c) => Boolean(c.args.handoff)).join(",") === "false,false"));
  check("Task meta strip adds Assignee pills and updates Comment wake hint",
    (await page.locator("#side-peek .task-comment-hint").textContent()).includes("@pi, @reviewer"));
  await page.waitForFunction((id) => {
    const records = window.__STATE__.taskRecords.get(`task:${id}`);
    const at = records?.at(-1)?.at;
    return at && document.querySelector(`.task-row[data-task-id="${id}"] .task-row-relative`)?.dataset.relativeTime === at;
  }, taskId);
  check("Task list time follows the latest activity record", true);
  // Advance the clock without changing the rendered node or the Record.
  const now = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(new Date(now + 120000));
  await page.waitForFunction((id) => document.querySelector(`.task-row[data-task-id="${id}"] .task-row-relative`)?.textContent === "2m", taskId);
  check("Task list relative time advances without a board refresh", true);
  await page.clock.setFixedTime(new Date());

  // Seed a Task-scoped Decision + Worker run + status change, then answer Decision card.
  const askSeq = await page.evaluate(async ([tid, pId]) => {
    const w = await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: tid, agent: "codex", prompt: "Verify WAL crash recovery" });
    window.__MOCK__.settleWorker(w.id, "done", "", "Verified 500 appends cleanly.");
    await window.__TAURI_INTERNALS__.invoke("task_status", { task: tid, set: "waiting", text: "Waiting on release decision" });
    return window.__MOCK__.taskAsk(tid, "Approve merging PR #159 now?", ["Merge & Release", "Wait"], pId);
  }, [taskId, piId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector(`#workspace-view .task-row[data-task-id="${taskId}"]`);
  check("Project header omits done/total completion counter",
    (await page.locator("#workspace-view .project-progress").count()) === 0);

  await page.waitForSelector("#side-peek .decision-card");
  await page.getByRole("tab", { name: /^Files/ }).click();
  check("open Task question stays visible on the Files tab", await page.locator("#side-peek .decision-card").isVisible());
  await page.getByRole("tab", { name: /^Activity$/ }).click();
  await page.evaluate(([tid, bot]) => window.__MOCK__.noteTask(tid, "Saved progress", bot, true), [taskId, piId]);
  await page.evaluate(([tid, bot]) => window.__MOCK__.noteTask(tid, "80/100 checks verified", bot, true), [taskId, piId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.locator("#side-peek .timeline-list").getByText("80/100 checks verified").waitFor();
  const progress = page.locator("#side-peek .timeline-item").filter({ hasText: "Saved progress" });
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

  const status = page.locator("#side-peek [data-select-name='status']");
  const statusCalls = await page.evaluate(() => window.__STATE__.calls.filter((c) => c.cmd === "task_status").length);
  await status.click();
  await page.locator(".select-menu [role='option'][data-value='delivered']").click();
  await page.waitForSelector("#side-peek input[name='status_reason']");
  check("choosing Delivered requires an explicit reason before writing status",
    await page.evaluate((count) => window.__STATE__.calls.filter((c) => c.cmd === "task_status").length === count, statusCalls)
    && await page.getByRole("button", { name: "Mark delivered" }).isDisabled());
  check("closing a Task explains what happens to Workers", await page.getByText("Closing this Task stops any active Workers.").isVisible());
  const reason = page.locator("#side-peek input[name='status_reason']");
  await reason.press("Escape");
  check("Escape closes the status form and keeps the Task pane open",
    await reason.count() === 0 && await status.evaluate((node) => node === document.activeElement));
  const statusWidthBefore = await status.evaluate((node) => node.getBoundingClientRect().width);
  await status.click();
  await page.locator(".select-menu [role='option'][data-value='delivered']").click();
  await reason.waitFor();
  check("Status select stays uncrushed when status reason form expands",
    await status.evaluate((node, before) => {
      const rect = node.getBoundingClientRect();
      return rect.width >= before - 1 && node.scrollWidth <= node.clientWidth + 1;
    }, statusWidthBefore));
  await reason.fill("Verified the release candidate.");
  await page.getByRole("button", { name: "Mark delivered", exact: true }).click();
  await page.waitForFunction((tid) => window.__STATE__.calls.some((c) => c.cmd === "task_status" && c.args.task === tid && c.args.set === "delivered"), taskId);
  check("Delivered confirmation writes only after the reason is submitted", true);
  await page.locator("#workspace-view .group-title", { hasText: "Done 1" }).waitFor();
  check("Project Board moves Task into Done group when delivered", true);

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
  // Recent Done Tasks stay visible by default; reopen the delivered Task directly.
  await page.locator(`#workspace-view .task-row[data-task-id="${taskId}"]`).click();
  await page.getByRole("tab", { name: /^Activity$/ }).click();
  await page.locator("#side-peek .timeline-new-divider").waitFor();
  check("revisiting a Task after a new Bot note surfaces the New activity divider",
    await page.locator("#side-peek .timeline-item.is-new").filter({ hasText: "Post-delivery verification note" }).isVisible());
});

scenario("Deliverable HTML preview and Terminal target switching", async (page, check) => {
  await page.addInitScript(() => {
    if (window === window.top) localStorage.setItem("tearoom.drawerWidth", "2000px");
  });
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Release");
  await createTask(page, "Check walkthrough deliverable", "Confirm sandboxed HTML preview survives poll.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  await page.evaluate(async ([tid, bot, direct]) => {
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: direct, as: bot, text: "Working on **#1** now." });
    await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: tid, agent: "pi", prompt: "Check the terminal layout" });
  }, [taskId, ...(await page.evaluate(() => [window.__STATE__.bots[0].id, window.__STATE__.bots[0].directProjectId]))]);

  const activityTab = page.getByRole("tab", { name: /^Activity$/ });
  const filesTab = page.getByRole("tab", { name: /^Files(?: \d+)?$/ });
  check("Task detail opens on Activity and keeps Files in a separate tab",
    await activityTab.getAttribute("aria-selected") === "true" && await filesTab.count() === 1);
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
  await page.getByRole("button", { name: /walkthrough\.html Hide/ }).press("Enter");
  check("the file button collapses its preview from the keyboard", !await page.locator("#file-drawer iframe.preview-html-frame").isVisible());
  await activityTab.click();
  check("Activity tab restores the Task timeline", await activityTab.getAttribute("aria-selected") === "true"
    && (await page.locator("#side-peek .timeline-section").count()) === 1);
  await page.locator("#side-peek .peek-bar button[aria-label='Close Task']").click();
  await page.waitForSelector("#side-peek", { state: "hidden" });

  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector("#workspace-view .bot-direct-page");
  const viewWidthBeforeTerminal = await page.evaluate(() => document.getElementById("workspace-view").getBoundingClientRect().width);
  const openBotTerminal = async () => {
    await page.locator(".bot-direct-page .head-actions").getByRole("button", { name: "Open terminal", exact: true }).click();
  };
  await openBotTerminal();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForTimeout(300);
  await page.waitForFunction(() => {
    const r = document.getElementById("drawer")?.getBoundingClientRect();
    return r && r.right <= window.innerWidth + 1;
  });
  const rects = await page.evaluate(() => ({
    view: document.getElementById("workspace-view").getBoundingClientRect().toJSON(),
    rail: document.getElementById("workspace-rail").getBoundingClientRect().toJSON(),
    drawer: document.getElementById("drawer").getBoundingClientRect().toJSON(),
    innerWidth: window.innerWidth,
  }));
  check("Bot terminal opens as a right overlay without squeezing the main canvas",
    Math.abs(rects.view.width - viewWidthBeforeTerminal) <= 1
    && rects.drawer.width > 300 && rects.drawer.left >= rects.rail.right - 1
    && rects.drawer.right <= rects.innerWidth + 1,
    JSON.stringify({ viewWidthBeforeTerminal, rects }));
  await page.keyboard.press("Escape");
  await page.waitForSelector("#drawer", { state: "hidden" });
  check("Escape closes the overlay terminal drawer cleanly", true);

  await openBotTerminal();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(() => window.__STATE__.calls.some(({ cmd }) => cmd === "attach_panel"));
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

  await page.locator(`#workspace-view .task-link[data-task-id="${taskId}"]`).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.getByRole("tab", { name: /^Workers/ }).click();
  const workerTerminal = page.locator("#side-peek .active-worker-row .worker-row-trigger").first();
  await workerTerminal.waitFor();
  await workerTerminal.click();
  await page.waitForFunction(() => document.querySelector("#drawer-title")?.textContent.includes("worker-1"));
  await page.waitForFunction(() => window.__STATE__.calls.some(({ cmd, args }) => cmd === "attach_panel" && args.worker === "worker-1"));
  check("clicking a different Worker target switches the existing drawer",
    await page.locator("#drawer-title").textContent().then((text) => text.includes("worker-1")));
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
}, { viewport: { width: 1280, height: 820 }, colorScheme: "light" });

scenario("Overlay sheet resize, responsive layout, and scroll owners", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Resizable workspace");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const boardWidthBeforePeek = await page.evaluate(() => document.getElementById("workspace-view").getBoundingClientRect().width);
  await createTask(page, "Check pane sizing", "Resize the navigation and Task panes without losing the Task.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  const railResize = page.locator("#rail-resize");
  const peekResize = page.locator("#peek-resize");
  check("Desktop panes expose keyboard and pointer resize handles",
    await railResize.count() === 1 && await peekResize.count() === 1
    && await railResize.getAttribute("role") === "separator"
    && await peekResize.getAttribute("role") === "separator");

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
  check("Pane widths are remembered", await page.evaluate(() =>
    Number(localStorage.getItem("tearoom.workspace-rail.width")) === Math.round(document.querySelector(".rail").getBoundingClientRect().width)
    && Number(localStorage.getItem("tearoom.side-peek.width")) === Math.round(document.querySelector(".side-peek").getBoundingClientRect().width)));
  await peekResize.press("End");
  check("The board keeps its full stage width when Task Peek hits max width",
    Math.abs((await page.locator("#workspace-view").boundingBox()).width - afterRail.view) <= 1);
  for (let step = 0; step < 7; step++) await peekResize.press("ArrowRight");
  await railResize.press("ArrowLeft");

  await page.evaluate(async ([tid, bid]) => {
    await window.__TAURI_INTERNALS__.invoke("task_update", { task: tid, assignBots: [bid] });
    window.__MOCK__.noteTask(tid, "First batch verified.\n\n" + "Failure logs are available for review. ".repeat(8), bid, true);
    window.__MOCK__.noteTask(tid, "80/100 checked · 72 passed · 7 failed · 1 for review.", bid, true);
    window.__MOCK__.noteTask(tid, "Please keep the failure logs.");
    await window.__TAURI_INTERNALS__.invoke("worker_spawn", { task: tid, agent: "pi", prompt: "Inspect alignment" });
  }, [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.locator(".timeline-message.is-owner").filter({ hasText: "Please keep the failure logs." }).waitFor();
  check("Owner and Bot comments have distinct presentation",
    await page.locator(".timeline-message.is-owner").filter({ hasText: "Please keep the failure logs." }).count() === 1
    && await page.locator(".timeline-message:not(.is-owner)").filter({ hasText: "80/100 checked" }).count() === 1);
  const report = page.locator(".timeline-message-details");
  await report.locator("summary").click();
  check("Long Bot updates can be expanded", await report.locator(".timeline-message-full").isVisible());
  await report.locator("summary").click();

  await page.getByRole("tab", { name: /^Workers/ }).click();
  const workerTerm = page.locator("#side-peek .active-worker-row .worker-row-trigger").first();
  await workerTerm.waitFor();
  await workerTerm.click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForSelector("#drawer-term .xterm-viewport");

  const alignment = await page.evaluate(() => {
    const titlebarInset = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--titlebar-inset")) || 0;
    const expectedTopbar = 56 + titlebarInset;
    const railHead = document.querySelector(".rail-head")?.getBoundingClientRect();
    const f6 = document.querySelector("#workspace-view .f6-head")?.getBoundingClientRect();
    const peek = document.querySelector("#side-peek .peek-bar")?.getBoundingClientRect();
    const drawer = document.querySelector("#drawer .drawer-head")?.getBoundingClientRect();
    const railBrand = document.querySelector(".rail-brand")?.getBoundingClientRect();
    const roomTitle = document.querySelector("#workspace-view .room-title")?.getBoundingClientRect();
    const railSections = [...document.querySelectorAll(".rail-section")].map((n) => n.getBoundingClientRect().left);
    const projectIcon = document.querySelector("#rail-projects .rail-item-icon")?.getBoundingClientRect();
    const botAvatar = document.querySelector("#rail-bots .rail-bot-avatar")?.getBoundingClientRect();
    const settingsIcon = document.querySelector("#workspace-settings-button .rail-item-icon")?.getBoundingClientRect();
    const railProjectTitle = document.querySelector("#rail-projects .rail-item-title")?.getBoundingClientRect();
    const railBotName = document.querySelector("#rail-bots .rail-bot-name")?.getBoundingClientRect();
    const settingsTitle = document.querySelector("#workspace-settings-button .rail-item-title")?.getBoundingClientRect();
    const addProject = document.querySelector("#add-project-btn")?.getBoundingClientRect();
    const addBot = document.querySelector("#add-bot-btn")?.getBoundingClientRect();
    const midY = (rect) => rect ? rect.top + rect.height / 2 : null;
    return {
      expectedTopbar,
      heights: [f6?.height, peek?.height, drawer?.height, railHead?.height],
      bottoms: [f6?.bottom, peek?.bottom, drawer?.bottom],
      brandMidY: midY(railBrand),
      titleMidY: midY(roomTitle),
      railBrandLeft: railBrand?.left,
      railIconAxes: [...railSections, projectIcon?.left, botAvatar?.left, settingsIcon?.left],
      railTextAxes: [railProjectTitle?.left, railBotName?.left, settingsTitle?.left],
      addRights: [addProject?.right, addBot?.right],
      boardColumnsCount: document.querySelectorAll(".task-board-columns").length,
      nonNeedsRowStateCount: document.querySelectorAll(".task-row .task-row-state").length,
    };
  });
  check("split-pane topbars lock to topbar-h + titlebar-inset with aligned content centerline and bottom hairline",
    alignment.heights.every((h) => typeof h === "number" && Math.abs(h - alignment.expectedTopbar) <= 1)
    && Math.abs(alignment.bottoms[0] - alignment.bottoms[1]) <= 1
    && Math.abs(alignment.bottoms[1] - alignment.bottoms[2]) <= 1
    && typeof alignment.brandMidY === "number"
    && typeof alignment.titleMidY === "number"
    && Math.abs(alignment.brandMidY - alignment.titleMidY) <= 2,
    JSON.stringify(alignment));
  check("left rail aligns brand, section labels, icons/avatars on 20px axis and titles on one text axis",
    typeof alignment.railBrandLeft === "number"
    && Math.abs(alignment.railBrandLeft - 20) <= 2
    && alignment.railIconAxes.every((left) => typeof left === "number" && Math.abs(left - alignment.railBrandLeft) <= 2)
    && alignment.railTextAxes.every((left) => typeof left === "number" && Math.abs(left - alignment.railTextAxes[0]) <= 2)
    && Math.abs((alignment.addRights[0] ?? 0) - (alignment.addRights[1] ?? 0)) <= 2,
    JSON.stringify(alignment));
  check("decluttered Project Board omits redundant column header and repeated status text",
    alignment.boardColumnsCount === 0 && alignment.nonNeedsRowStateCount === 0,
    JSON.stringify(alignment));

  const botHeights = await page.locator("#rail-bots .rail-bot-item").evaluateAll((nodes) => nodes.map((n) => n.getBoundingClientRect().height));
  check("Bot rail rows share uniform single-line height",
    botHeights.length > 0 && Math.max(...botHeights) - Math.min(...botHeights) <= 2,
    JSON.stringify(botHeights));

  await page.locator("#rail-collapse-btn").click({ force: true });
  await page.locator("#rail-expand-btn").waitFor();
  const collapsedCheck = await page.evaluate(() => {
    const rail = document.getElementById("workspace-rail")?.getBoundingClientRect();
    const expand = document.getElementById("rail-expand-btn")?.getBoundingClientRect();
    const title = document.querySelector("#workspace-view .room-title")?.getBoundingClientRect();
    return {
      railHidden: !rail || rail.width === 0,
      noOverlap: Boolean(expand && title && (expand.right <= title.left || expand.bottom <= title.top)),
    };
  });
  check("desktop sidebar collapse hides rail without overlapping title",
    collapsedCheck.railHidden && collapsedCheck.noOverlap, JSON.stringify(collapsedCheck));
  await page.keyboard.press(`${mod}+\\`);
  await page.locator("#workspace-rail").waitFor();
  check("desktop sidebar shortcut restores rail cleanly", await page.locator("#workspace-rail").isVisible());

  for (const [width, height] of [[1440, 820], [760, 620]]) {
    await page.setViewportSize({ width, height });
    await page.waitForFunction(() => {
      const rect = document.getElementById("drawer")?.getBoundingClientRect();
      return rect && rect.left >= -1 && rect.right <= innerWidth + 1;
    });
    await page.waitForTimeout(100);
    const metrics = await page.evaluate(() => {
      const app = document.getElementById("app");
      const drawer = document.getElementById("drawer");
      const term = document.getElementById("drawer-term");
      const peek = document.getElementById("side-peek");
      const peekPanel = peek.querySelector(".peek-panel");
      const peekScroll = peek.querySelector(".peek-scroll");
      const viewport = document.querySelector("#drawer-term .xterm-viewport");
      const visible = (node) => Boolean(node?.offsetWidth) && getComputedStyle(node).visibility !== "hidden";
      const drawerRect = drawer.getBoundingClientRect();
      return {
        drawerInside: drawerRect.left >= -1 && drawerRect.right <= innerWidth + 1,
        noPageOverflow: [document.documentElement, document.body, app].every((node) =>
          node.scrollWidth <= node.clientWidth + 1 && node.scrollHeight <= node.clientHeight + 1),
        appOverflow: getComputedStyle(app).overflow,
        rightHandles: ["peek-resize", "drawer-resize"].filter((id) => visible(document.getElementById(id))).length,
        peekHandleVisible: visible(document.getElementById("peek-resize")),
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
    check(`${width}px: open Task Peek and Terminal cause no page overflow and keep single resize/scroll owners`,
      metrics.noPageOverflow && metrics.drawerInside && metrics.appOverflow === "hidden"
      && metrics.rightHandles === (width > 760 ? 1 : 0) && !metrics.peekHandleVisible
      && metrics.drawerOverflow === "hidden" && metrics.termOverflow === "hidden"
      && ["auto", "scroll"].includes(metrics.viewportOverflowY)
      && metrics.drawerFits && metrics.termFits
      && metrics.peekOverflow === "hidden" && metrics.peekScrollOverflowY === "auto" && metrics.peekFits,
      JSON.stringify(metrics));
  }

  await page.setViewportSize({ width: 1440, height: 820 });
  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });
  await page.locator("#workspace-view .f6-head").click({ position: { x: 260, y: 24 } });
  await page.waitForSelector("#side-peek", { state: "hidden" });
  check("clicking outside Task Side Peek on the main canvas closes the peek",
    await page.locator("#side-peek").isHidden());
  check("Task Board retains the outer view as its vertical scroller",
    await page.locator("#workspace-view").evaluate((node) => getComputedStyle(node).overflowY === "auto"));

  // Filter toggle stays hidden below 5 Tasks; at 5+ Tasks the bar stays collapsed until Filter is toggled.
  const filterToggle = page.locator("#workspace-view button.task-filter-toggle");
  const filter = page.getByRole("searchbox", { name: "Filter Tasks" });
  check("Project Task filter toggle and bar stay hidden on small boards",
    (await filterToggle.count()) === 0 && (await filter.count()) === 0);
  await page.evaluate(async (pid) => {
    for (let i = 2; i <= 5; i++) {
      await window.__TAURI_INTERNALS__.invoke("task_create", { project: pid, title: `Board task ${i}`, description: "" });
    }
  }, projectId);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await filterToggle.waitFor();
  check("Project Task filter bar stays collapsed by default at 5+ Tasks", (await filter.count()) === 0);
  await filterToggle.click();
  await filter.waitFor();
  const rows = page.locator("#workspace-view .task-row");
  await filter.fill("no-matching-task");
  check("Project Task search filters out unmatched rows", await rows.count() === 0);
  await filter.fill("");
  check("Clearing Project Task search restores matching rows", await rows.count() > 0);
  await filterToggle.click();
  check("Clicking Filter toggle again collapses the filter bar", (await filter.count()) === 0);

  check("Project header omits done counter and places Group by next to Filter",
    (await page.locator("#workspace-view .project-progress").count()) === 0
    && (await page.locator("#workspace-view button.task-group-toggle").count()) === 1);
  await page.locator("#workspace-view button.task-group-toggle").click();
  await page.getByRole("menuitem", { name: "Tag", exact: true }).click();
  await page.getByRole("menu").waitFor({ state: "hidden" });
  await page.locator("#workspace-view .group-title", { hasText: "Untagged" }).waitFor();
  await page.locator("#workspace-view button.task-group-toggle").click();
  await page.getByRole("menuitem", { name: "Status", exact: true }).click();
  await page.getByRole("menu").waitFor({ state: "hidden" });

  await page.locator('#workspace-view [aria-label="Project menu"]').click();
  await page.getByRole("menu").waitFor();
  check("Project menu omits Add-type items",
    (await page.getByRole("menuitem", { name: "Add description", exact: true }).count()) === 0
    && (await page.getByRole("menuitem", { name: "Add schedule", exact: true }).count()) === 0);
  await page.getByRole("menuitem", { name: "Edit description", exact: true }).click();
  const descInput = page.getByRole("textbox", { name: "Project description" });
  await descInput.fill("Main desktop workspace polish");
  await descInput.press("Enter");
  await page.waitForFunction(() => (document.querySelector(".project-title-trigger")?.getAttribute("title") || "").includes("Main desktop workspace polish"));
  check("Project description stays hidden at rest and surfaces on title tooltip",
    (await page.locator(".project-description").count()) === 0);
  await page.locator('#workspace-view [aria-label="Project menu"]').click();
  await page.getByRole("menu").waitFor();
  check("Project menu offers Edit description when description exists",
    (await page.getByRole("menuitem", { name: "Edit description", exact: true }).count()) === 1);
  await page.keyboard.press("Escape");
  await page.getByRole("menu").waitFor({ state: "hidden" });

  await page.evaluate((pid) => window.__MOCK__.wake(pid, "Verify wake row width"), projectId);
  await page.waitForSelector("#workspace-view .wake-row");
  check("Project Wake rows use readable main column width",
    await page.locator("#workspace-view .wake-row .task-row-main").evaluate((node) => node.getBoundingClientRect().width >= 120));

  await page.evaluate(async ([did, bid]) => {
    window.__MOCK__.ask(did, "Keep the question above the composer.", ["Yes", "No"]);
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: did, as: bid, text: "First reply aligned at canvas left" });
    await window.__TAURI_INTERNALS__.invoke("project_send", { project: did, as: bid, text: "Second reply for minimap alignment check" });
  }, [directId, botId]);
  await page.locator("#rail-bots .rail-bot-item").first().click();
  await page.waitForSelector(".ask-dock");
  check("Direct Chat anchors questions to the composer and hides the minimap on short threads", await page.evaluate(() => {
    const view = document.getElementById("workspace-view");
    const records = document.querySelector(".thread-records");
    const askDock = document.querySelector(".ask-dock");
    const composerDock = document.querySelector(".composer-dock");
    const title = document.querySelector("#workspace-view .room-title")?.getBoundingClientRect();
    const record = document.querySelector("#workspace-view .record-card:not(.is-owner)")?.getBoundingClientRect();
    const minimapCount = document.querySelectorAll("#workspace-view .thread-minimap").length;
    return getComputedStyle(view).overflow === "hidden"
      && getComputedStyle(records).overflowY === "auto"
      && askDock.parentElement === composerDock
      && !["auto", "scroll"].includes(getComputedStyle(askDock).overflowY)
      && minimapCount === 0
      && typeof record?.left === "number"
      && Math.abs(record.left - title.left) <= 2;
  }));
  for (const width of [760, 1440]) {
    await page.setViewportSize({ width, height: 820 });
    await page.waitForTimeout(80);
    const ok = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px Bot Direct Chat has zero horizontal overflow`, ok);
  }
}, { viewport: { width: 1440, height: 820 }, colorScheme: "dark" });

scenario("Bot session reset and workspace runtime recovery", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page);
  const directId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await page.evaluate(([project, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", {
    project, text: "A stuck prompt", to: [bot],
  }), [directId, botId]);
  await page.getByText("A stuck prompt", { exact: true }).waitFor();

  await page.locator(".bot-tab-bar").getByRole("button", { name: "New session", exact: true }).click();
  await page.getByRole("menuitem", { name: "New main session", exact: true }).click();
  await page.waitForSelector(".session-reset-divider");
  check("New session appends and renders a subtle boundary without hiding durable history",
    (await page.locator(".session-reset-divider").textContent()).includes("New session")
    && await page.getByText("A stuck prompt", { exact: true }).count() === 1);
  const newSessionCall = await page.evaluate(() => window.__STATE__.calls.find((call) => call.cmd === "project_new_session"));
  check("New session IPC explicitly confirms the destructive context boundary",
    newSessionCall?.args?.confirm === true && newSessionCall?.args?.project === directId);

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

  const disclosure = page.locator(".runtime-recovery-details summary");
  await disclosure.click();
  await page.locator("#workspace-notice [data-action='open-runtime-recovery']").click();
  await page.waitForSelector(".runtime-recovery-details[open]");
  check("the error shortcut reopens and focuses the visible runtime disclosure",
    await disclosure.evaluate((node) => node === document.activeElement && node.getBoundingClientRect().bottom <= innerHeight));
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

scenario("Agent picker, Settings, Appearance, Remote pairing, and narrow keyboard focus", async (page, check) => {
  await openWorkspace(page);
  await page.locator("#mobile-nav-toggle").click();
  await page.locator('#rail-scroll section[aria-label="Bots"]').hover();
  await page.locator("#add-bot-btn").click();
  await page.waitForSelector("#modal-host:not([hidden]) .onboarding-card");

  const agentSelect = page.locator("#modal-host [data-select-name='bot_agent']");
  await agentSelect.waitFor();
  await agentSelect.click();
  const agentMenu = page.locator(".select-menu");
  await agentMenu.waitFor();
  const groups = await agentMenu.locator(".menu-group-label").evaluateAll((nodes) => nodes.map((node) => node.textContent.trim()));
  check("Agent picker groups the long list as Installed and Not installed",
    groups.includes("Installed") && groups.includes("Not installed")
    && await agentMenu.locator("[role='option']").count() >= 40);
  await page.keyboard.press("Escape");
  check("Agent picker defaults to the configured Agent",
    await agentSelect.getAttribute("data-value") === "pi");

  const launchInput = page.locator("#modal-host textarea[name='launch_command']");
  await agentSelect.focus();
  await agentSelect.press("l");
  await page.waitForFunction(() => document.querySelector("[data-select-name='bot_agent']")?.getAttribute("data-value") === "late-agent");
  check("Agent picker reaches the late Agent from the keyboard and populates its base command",
    await launchInput.inputValue() === "late-agent --profile safe");
  await launchInput.fill("late-agent --profile safe --model late-model");
  await page.getByRole("button", { name: "Create Bot", exact: true }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#workspace-view .bot-direct-page");
  check("saving the late Agent preserves its edited launch command",
    await page.evaluate(() => JSON.stringify(window.__STATE__.bots[0].command)
      === JSON.stringify(["late-agent", "--profile", "safe", "--model", "late-model"])));

  await page.locator("#mobile-nav-toggle").click();
  await page.locator("#workspace-settings-button").click();
  await page.waitForSelector("#workspace-view .workspace-settings h1");
  check("global Settings is reachable from the workspace rail",
    await page.locator("#workspace-view .workspace-settings h1").textContent() === "Settings");
  const appearance = page.locator("#workspace-view .workspace-settings [data-select-name='appearance']");
  await appearance.click();
  check("Settings exposes System, Light, and Dark appearance choices",
    await page.locator(".select-menu [role='option']").evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-value")).sort().join(",")
      === "dark,light,system"));
  await page.keyboard.press("Escape");
  await page.locator("#workspace-view .worker-add-trigger").click();
  await page.locator(".worker-add-panel").getByRole("menuitem", { name: "Codex", exact: true }).click();
  const codexModel = page.locator("input[name='worker_model_codex']");
  await codexModel.waitFor();
  await codexModel.fill("gpt-test");
  await codexModel.blur();
  await page.waitForFunction(() => window.__STATE__.workerPolicy.agents.codex?.model === "gpt-test");
  const worktreeToggle = page.locator('input[name="worker_worktree_prompt"]');
  check("worktree prompt checkbox starts unchecked", !(await worktreeToggle.isChecked()));
  await worktreeToggle.check();
  await page.getByText("Worker access saved.").waitFor();
  await page.waitForFunction(() => window.__STATE__.workerPolicy.worktreePrompt === true);
  check("Worker access saves model and worktreePrompt through IPC into workspace policy",
    await page.evaluate(() => window.__STATE__.workerPolicy.agents.codex.allowed === true
      && window.__STATE__.workerPolicy.agents.codex.model === "gpt-test"
      && window.__STATE__.workerPolicy.worktreePrompt === true));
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
  const disconnect = remote.getByRole("button", { name: "Disconnect all", exact: true });
  await disconnect.waitFor();
  check("cancel while a phone session is live preserves the paired device",
    (await remote.textContent()).includes("1 paired device")
    && (await remote.getByText("Pairing invitation canceled.", { exact: true }).count()) === 0);
  await remote.getByRole("button", { name: "Add device" }).click();
  const qr = remote.getByRole("img", { name: "QR code for remote device pairing" });
  await qr.waitFor();
  await page.evaluate(() => { window.__STATE__.remote.tablet = true; window.__STATE__.remote.pending = false; });
  await qr.waitFor({ state: "hidden" });
  check("a consumed invitation disappears while remote access stays on", await disconnect.isVisible());
  await remote.getByText("Paired devices", { exact: true }).click();
  const tablet = remote.getByRole("button", { name: "Disconnect Tablet (device-1)" });
  const phone = remote.getByRole("button", { name: "Disconnect Phone (device-0)" });
  await tablet.waitFor();
  check("both devices show grant expiry", await remote.getByText(/Paired .*Expires /).count() === 2);
  await tablet.click();
  await tablet.waitFor({ state: "detached" });
  check("revoking the tablet keeps the phone paired", await phone.isVisible()
    && (await remote.textContent()).includes("1 paired device"));
  await page.evaluate(() => { window.__STATE__.remote.connected = false; });
  await remote.getByText(/No paired devices/).waitFor();
  check("an active listener can be stopped after the last phone logs out", await disconnect.isVisible());
  await disconnect.click();
  await remote.getByRole("button", { name: "Connect phone", exact: true }).waitFor();
  check("Disconnect ends the remote session and returns to pairing",
    (await remote.getByRole("button", { name: "Disconnect all", exact: true }).count()) === 0);
  await remote.getByRole("button", { name: "Connect phone", exact: true }).click();
  await remote.getByRole("button", { name: "Cancel", exact: true }).waitFor();
  await remote.getByRole("button", { name: "Cancel", exact: true }).click();
  await remote.getByText("Pairing invitation canceled.", { exact: true }).waitFor();
  check("cancel with no connected session confirms the invitation was canceled",
    await remote.getByRole("button", { name: "Connect phone", exact: true }).isVisible());

  const pick = async (trigger, value) => {
    await trigger.click();
    await page.locator(`.select-menu [role='option'][data-value='${value}']`).click();
  };
  const initialBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await pick(appearance, "light");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light");
  const lightBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await pick(appearance, "dark");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "dark");
  const darkBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  await pick(appearance, "system");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "dark");
  const systemBg = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
  check("Settings applies Light, Dark, and System to the document theme",
    lightBg !== darkBg && darkBg === initialBg && systemBg === darkBg);

  await pick(appearance, "light");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light");
  await page.reload({ waitUntil: "networkidle" });
  await page.waitForSelector("#app:not([hidden])");
  await page.waitForFunction(() => document.documentElement.dataset.appearance === "light");
  check("Settings preference persists across a full reload",
    await page.evaluate(() => document.documentElement.dataset.appearance === "light"));
  await page.keyboard.press("Control+,");
  await page.waitForSelector("#workspace-view .workspace-settings [data-select-name='appearance']");
  check("reopened Settings reflects the persisted appearance choice",
    await page.locator("#workspace-view .workspace-settings [data-select-name='appearance']").getAttribute("data-value") === "light");

  // Narrow-viewport Task keyboard focus round-trip at the same 760x620 size.
  await page.locator("#mobile-nav-toggle").click();
  await page.locator('#rail-scroll section[aria-label="Projects"]').hover();
  await createZeroBotProject(page, "Design Review");
  await createTask(page, "Review the desktop handoff", "Verify keyboard focus round-trip.");
  const row = page.locator("#workspace-view .task-row").filter({ hasText: "Review the desktop handoff" }).locator(".task-row-hit");
  await page.getByRole("button", { name: "Close Task" }).press("Escape");
  await row.press("Enter");
  const close = page.getByRole("dialog", { name: "Review the desktop handoff" }).getByRole("button", { name: "Close Task" });
  await close.waitFor();
  check("narrow Task opens with keyboard focus and hides the covered board",
    await close.evaluate((node) => node === document.activeElement) && !await row.isVisible());
  await page.keyboard.press("Escape");
  await row.waitFor();
  check("Escape returns keyboard focus to the originating Task row", await row.evaluate((node) => node === document.activeElement));
  await page.setViewportSize({ width: 390, height: 844 });
  check("phone Project heading fits beside accessible compact actions",
    await page.locator(".project-title-trigger").evaluate((title) =>
      title.scrollWidth <= title.clientWidth + 1 && title.clientWidth <= title.parentElement.clientWidth + 1)
    && await page.getByRole("button", { name: "Group tasks", exact: true }).isVisible());
}, { viewport: { width: 760, height: 620 }, colorScheme: "dark", reducedMotion: true });

scenario("Unified composer: mentions, IME, multiline, undo, and drafts", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  const piId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await createZeroBotProject(page, "Composer Contracts");
  await createTask(page, "Composer draft task", "Verify the shared editor contract.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);
  const box = page.locator("#side-peek [name='task_comment']");
  await box.waitFor();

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
});

scenario("Bot Schedules modal lifecycle and Wake terminal", async (page, check) => {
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
  await patrolCard.getByRole("button", { name: new RegExp(`^Open Wake e${seeded.seq} terminal$`) }).click();
  await page.waitForSelector("#modal-host", { state: "hidden" });
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(([did, seq]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "attach_panel" && args.project === did && args.wake?.seq === seq && args.wake?.occurrence === 4), [directId, seeded.seq]);
  check("Wake terminal trigger closes the modal and attaches the live Wake terminal", true);
});

scenario("Task Wait strip lifecycle, command wait, and ProjectWakes isolation", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Wait Board");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  await createTask(page, "Await external vendor", "Wait for reply or verification script.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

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

scenario("Task Bot Sessions UI: warm Direct session strip and direct terminal", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3-Flash");
  await createZeroBotProject(page, "Unified Sessions");
  const projectId = await page.evaluate(() => window.__STATE__.projects.find((p) => !p.directBotId).id);
  const botId = await page.evaluate(() => window.__STATE__.bots[0].id);
  const directProjectId = await page.evaluate(() => window.__STATE__.bots[0].directProjectId);
  await createTask(page, "Warm direct session task", "Verify task reflects assigned Bot warm Direct session.");
  const taskId = await page.evaluate(() => window.__STATE__.tasks[0].id);

  // Assign @pi; while cold or warm-idle, no task-bot-sessions strip clutters the Task Side Peek.
  await page.locator("#side-peek .assignee-add").click();
  await page.locator(".assignee-menu").getByRole("menuitem", { name: "@pi", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll("#side-peek .assignee-pill").length === 1);
  check("cold Task Bot session keeps Task Side Peek uncluttered",
    await page.locator("#side-peek .task-bot-sessions").count() === 0);

  await page.evaluate(([tid, bid]) => window.__MOCK__.setTaskSession(tid, bid, {
    live: true, status: "idle", activity: "", unread: 0, attention: "",
  }), [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  check("warm idle Task Bot session stays hidden without duplicating Assigned pill",
    await page.locator("#side-peek .task-bot-sessions").count() === 0);

  // Live working Bot Direct session appears in .task-bot-sessions with terminal trigger and accurate deliveryHint.
  await page.evaluate(([tid, bid]) => window.__MOCK__.setTaskSession(tid, bid, {
    live: true, status: "working", activity: "Running isolated tests", unread: 0, attention: "",
  }), [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  const botRow = page.locator(`#side-peek .task-bot-row[data-task-bot="${botId}"]`);
  await botRow.waitFor();
  check("live warm Direct session renders in TaskBotThreads with status and terminal trigger",
    (await botRow.textContent()).includes("@pi")
    && (await botRow.textContent()).includes("Working · Running isolated tests")
    && await botRow.getByRole("button", { name: "Open @pi terminal", exact: true }).isVisible());
  const hintText = await page.locator(`#task-comment-hint-${taskId}`).textContent();
  check("Task comment deliveryHint reflects working Direct session for queue vs follow-up",
    hintText.includes("@pi") && hintText.toLowerCase().includes("queue"));

  // Clicking >_ opens the Bot's Direct Project terminal ({ project: directProjectId, bot }).
  await botRow.getByRole("button", { name: "Open @pi terminal", exact: true }).click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(([did, bid]) => window.__STATE__.calls.some(({ cmd, args }) =>
    cmd === "attach_panel" && args.project === did && args.bot === bid && !args.task && !args.worker), [directProjectId, botId]);
  check("Task Bot terminal trigger opens the Bot's Direct Project warm terminal", true);
  check("Task Bot terminal drawer keeps no restart action in its top bar",
    await page.locator("#drawer-stop").count() === 0 && await page.locator("#drawer-restart").count() === 0);
  await page.locator("#drawer-close").click();
  await page.waitForSelector("#drawer", { state: "hidden" });

  // Blocked / attention Direct session raises amber is-needs strip with Open terminal only (no per-Task Restart).
  await page.evaluate(([tid, bid]) => window.__MOCK__.setTaskSession(tid, bid, {
    live: true, status: "blocked", activity: "Waiting on approval", unread: 1, attention: "Needs approval",
  }), [taskId, botId]);
  await page.locator(`#rail-projects .rail-project-item[data-project-id="${projectId}"]`).click();
  await page.waitForSelector(`#side-peek .task-bot-row.is-needs[data-task-bot="${botId}"]`);
  check("blocked Direct session shows needs-you styling with Open terminal and no misleading Restart button",
    await botRow.getByRole("button", { name: "Open @pi terminal", exact: true }).isVisible()
    && await botRow.getByRole("button", { name: "Restart", exact: true }).count() === 0);

  // Task ⋯ menu keeps Edit and Delete only.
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

scenario("Bot Direct Chat session tab bar, side tabs, and Main reset", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3");
  const { botId, directId } = await page.evaluate(() => ({
    botId: window.__STATE__.bots[0].id,
    directId: window.__STATE__.bots[0].directProjectId,
  }));

  await page.waitForSelector(".bot-tab-bar .bot-tab-add");
  const mainTab = page.locator(".bot-tab-bar").getByRole("tab", { name: "Main" });
  const newSessionBtn = page.locator(".bot-tab-bar").getByRole("button", { name: "New session", exact: true });
  await newSessionBtn.click();
  const hasMenuItems = await page.getByRole("menuitem", { name: "New side session", exact: true }).isVisible()
    && await page.getByRole("menuitem", { name: "New main session", exact: true }).isVisible();
  check("Main alone hides the tab strip and + offers both session actions",
    await mainTab.count() === 0 && await newSessionBtn.isVisible() && hasMenuItems);
  await page.keyboard.press("Escape");

  await page.evaluate(([project, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", {
    project, text: "Main topic alpha", to: [bot],
  }), [directId, botId]);
  await page.getByText("Main topic alpha", { exact: true }).waitFor();

  await newSessionBtn.click();
  await page.getByRole("menuitem", { name: "New main session", exact: true }).click();
  await page.waitForSelector(".session-reset-divider");
  check("New main session menu item appends session_reset boundary on Main",
    await page.evaluate((did) => window.__STATE__.calls.some((c) => c.cmd === "project_new_session" && c.args.project === did && c.args.confirm === true), directId));

  await newSessionBtn.click();
  await page.getByRole("menuitem", { name: "New side session", exact: true }).click();
  const sideTab = page.locator(".bot-tab-bar").getByRole("tab", { name: "Side 1" });
  await sideTab.waitFor();
  check("clicking + creates Side 1 tab, switches to it, and isolates its transcript from Main",
    await sideTab.getAttribute("aria-selected") === "true"
    && await mainTab.getAttribute("aria-selected") === "false"
    && await page.getByText("Main topic alpha", { exact: true }).count() === 0
    && await page.locator("#rail-projects .rail-project-item").count() === 0);

  const sideId = await sideTab.getAttribute("data-thread-id");
  await page.evaluate(([project, bot]) => window.__TAURI_INTERNALS__.invoke("project_send", {
    project, text: "Side tangent beta", to: [bot],
  }), [sideId, botId]);
  await page.getByText("Side tangent beta", { exact: true }).waitFor();

  await mainTab.click();
  await page.getByText("Main topic alpha", { exact: true }).waitFor();
  check("switching back to Main restores Main transcript without Side records",
    await mainTab.getAttribute("aria-selected") === "true"
    && await page.getByText("Side tangent beta", { exact: true }).count() === 0);

  // Composer drafts and failed-send notices stay isolated when switching tabs.
  const composer = page.locator('[data-composer="project_message"]');
  await composer.click();
  await page.keyboard.type("Main unsent draft");
  await page.evaluate(() => { window.__STATE__.failNextProjectSend = true; });
  await page.locator(".project-composer button[type='submit']").click();
  await page.locator("#workspace-notice:not([hidden])").waitFor();
  check("send failure on Main shows workspace notice and keeps draft on Main",
    (await composer.textContent()).trim() === "Main unsent draft");

  await sideTab.click();
  await page.getByText("Side tangent beta", { exact: true }).waitFor();
  check("switching back to Side 1 preserves its separate records, isolates composer draft, and clears action notice",
    await sideTab.getAttribute("aria-selected") === "true"
    && await page.getByText("Main topic alpha", { exact: true }).count() === 0
    && (await page.locator('[data-composer="project_message"]').textContent()).trim() === ""
    && await page.locator("#workspace-notice").isHidden());

  await page.locator('[data-composer="project_message"]').click();
  await page.keyboard.type("Side 1 draft");
  await mainTab.click();
  await page.getByText("Main topic alpha", { exact: true }).waitFor();
  check("switching back to Main restores Main's draft without Side 1's draft",
    (await page.locator('[data-composer="project_message"]').textContent()).trim() === "Main unsent draft");

  await sideTab.click();
  await page.getByText("Side tangent beta", { exact: true }).waitFor();
  check("switching back to Side 1 restores Side 1's draft",
    (await page.locator('[data-composer="project_message"]').textContent()).trim() === "Side 1 draft");

  await sideTab.dblclick();
  const renameInput = page.locator(".bot-tab-rename");
  await renameInput.waitFor();
  await renameInput.fill("Debug branch");
  await renameInput.press("Enter");
  const renamedTab = page.locator(".bot-tab-bar").getByRole("tab", { name: "Debug branch" });
  await renamedTab.waitFor();
  check("double-clicking a side tab renames it via project_update",
    await renamedTab.getAttribute("aria-selected") === "true");

  // Add an empty second side tab and check responsive overflow at 760px and 1440px.
  await newSessionBtn.click();
  await page.getByRole("menuitem", { name: "New side session", exact: true }).click();
  const side2Tab = page.locator(".bot-tab-bar").getByRole("tab", { name: "Side 2" });
  await side2Tab.waitFor();
  for (const width of [760, 1440]) {
    await page.setViewportSize({ width, height: 820 });
    await page.waitForTimeout(60);
    const noOverflow = await page.evaluate(() => [document.documentElement, document.body, document.getElementById("app")]
      .every((node) => node.scrollWidth <= node.clientWidth + 1));
    check(`${width}px Bot Direct Chat with multiple tabs has zero horizontal overflow`, noOverflow);
  }
  await page.setViewportSize({ width: 1280, height: 820 });

  // Closing an empty side tab requires no dialog and returns to Main.
  await page.locator(".bot-tab-bar").getByRole("button", { name: "Close Side 2", exact: true }).click();
  await page.waitForFunction(() => !document.querySelector(".bot-tab-bar [aria-label='Close Side 2']"));
  check("closing an empty side tab removes it cleanly and returns focus to Main",
    await mainTab.getAttribute("aria-selected") === "true");

  // Closing a non-empty side tab confirms via Radix dialog and removes it.
  await renamedTab.click();
  await page.getByText("Side tangent beta", { exact: true }).waitFor();
  await page.locator(".bot-tab-bar").getByRole("button", { name: "Close Debug branch", exact: true }).click();
  const confirmDialog = page.locator(".confirm-dialog");
  await confirmDialog.waitFor();
  const sawConfirm = await confirmDialog.isVisible();
  await confirmDialog.getByRole("button", { name: "Close session", exact: true }).click();
  await page.waitForFunction(() => !document.querySelector(".bot-tab-bar [aria-label='Close Debug branch']"));
  await page.getByText("Main topic alpha", { exact: true }).waitFor();
  check("closing a non-empty side tab confirms deletion and returns cleanly to Main",
    sawConfirm
    && await newSessionBtn.isVisible()
    && await page.locator(".bot-tab-bar [role='tab']").count() === 0);
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

scenario("Desktop context menus replace browser default across workspace", async (page, check) => {
  await openWorkspace(page);
  await createZeroBotProject(page, "Menu Project");
  await createBotViaRail(page, "GLM-5.3");
  const { projectId, botId, directId } = await page.evaluate(() => ({
    projectId: window.__STATE__.projects.find((p) => !p.directBotId).id,
    botId: window.__STATE__.bots[0].id,
    directId: window.__STATE__.bots[0].directProjectId,
  }));
  await page.evaluate(async ([project, bot, direct]) => {
    await window.__TAURI_INTERNALS__.invoke("task_create", { project, title: "Inspect context menu", description: "Verify right click" });
    window.__STATE__.projectRecords.set(`project:${direct}`, [{
      seq: 1, scope: "project", scope_id: direct, author: bot, at: new Date().toISOString(),
      content: { text: "Hello from MenuBot" },
    }]);
  }, [projectId, botId, directId]);

  // 1. Empty chrome suppresses browser default contextmenu without showing a popup.
  const chromePrevented = await page.evaluate(() => {
    const header = document.querySelector(".rail-head");
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 60, clientY: 20 });
    header.dispatchEvent(event);
    return event.defaultPrevented;
  });
  check("empty chrome prevents default browser context menu and renders no popup",
    chromePrevented && await page.locator(".context-menu").count() === 0);

  // Project actions live in the workspace header, outside the navigation rail.
  const projectRow = page.locator(`#rail-projects [data-project-id="${projectId}"]`);
  await projectRow.click({ button: "right" });
  const menu = page.locator(".context-menu");
  check("Project rail right-click leaves navigation unchanged",
    await menu.count() === 0 && await page.locator(".bot-direct-page").isVisible());
  await projectRow.click();
  await page.getByRole("button", { name: "Project menu" }).click();
  const deleteProject = page.getByRole("menuitem", { name: "Delete Project" });
  await deleteProject.waitFor();
  check("Project header offers New Task and Delete Project",
    await page.getByRole("button", { name: /New Task/ }).first().isVisible());
  await page.keyboard.press("Escape");
  await deleteProject.waitFor({ state: "hidden" });

  // 3. Right-clicking a Bot row in the rail opens Bot actions and launches Settings.
  await page.locator(`#rail-bots [data-bot-id="${botId}"]`).click({ button: "right" });
  await menu.waitFor();
  check("Bot row context menu offers Open terminal, Schedules, Settings, and New session",
    await menu.getByRole("menuitem", { name: "Open terminal" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Schedules" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Settings" }).isVisible()
    && await menu.getByRole("menuitem", { name: "New session" }).isVisible());
  await menu.getByRole("menuitem", { name: "Settings" }).click();
  await page.locator("#modal-host").waitFor();
  check("clicking Settings in Bot context menu opens Bot Settings modal",
    await page.locator("#modal-host").isVisible());
  await page.keyboard.press("Escape");

  // 4. Right-clicking a Bot message offers Copy text and Reply; Reply wires composer.
  await page.locator(`#rail-bots [data-bot-id="${botId}"]`).click();
  await page.getByText("Hello from MenuBot", { exact: true }).waitFor();
  await page.locator(".record-card[data-seq='1']").click({ button: "right" });
  await menu.waitFor();
  check("Bot message context menu offers Copy text and Reply",
    await menu.getByRole("menuitem", { name: "Copy text" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Reply" }).isVisible());
  await menu.getByRole("menuitem", { name: "Reply" }).click();
  await page.locator(".composer-reply").waitFor();
  check("Reply in message context menu attaches reply context to composer",
    await page.locator(".composer-reply").isVisible());

  // 5. Right-clicking inside the composer opens the Tearoom Edit menu.
  await page.locator('[name="project_message"]').click({ button: "right" });
  await menu.waitFor();
  check("editable composer right-click opens Tearoom Edit menu instead of browser menu",
    await menu.getByRole("menuitem", { name: "Cut" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Copy" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Paste" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Select all" }).isVisible());
  await page.keyboard.press("Escape");

  // 6. Right-clicking a Task row opens Task actions and Open Task opens Side Peek.
  await page.locator(`#rail-projects [data-project-id="${projectId}"]`).click();
  const taskRow = page.locator(".task-row", { hasText: "Inspect context menu" });
  await taskRow.waitFor();
  await taskRow.click({ button: "right" });
  await menu.waitFor();
  check("Task row context menu offers Open Task, Copy #number, Copy title, and Delete Task",
    await menu.getByRole("menuitem", { name: "Open Task" }).isVisible()
    && await menu.getByRole("menuitem", { name: /^Copy #\d+$/ }).isVisible()
    && await menu.getByRole("menuitem", { name: "Copy title" }).isVisible()
    && await menu.getByRole("menuitem", { name: "Delete Task" }).isVisible());
  await menu.getByRole("menuitem", { name: "Open Task" }).click();
  await page.locator("#side-peek:not([hidden])").waitFor();
  check("Open Task in context menu opens Task Side Peek",
    await page.locator("#peek-title").textContent() === "Inspect context menu");
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

scenario("Desktop-hosted browser respects the paired session command list", async (page, check) => {
  await page.route("**/api/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/events") return route.fulfill({ status: 204 });
    const data = {
      "/api/session": { paired: true, workspaceId: "desktop", capabilities: { terminal: false, setTaskWorkspace: false },
        allowedCommands: ["workspace_snapshot", "available_agents", "project_create", "runtime_status"] },
      "/api/rpc/workspace_snapshot": { home: "/test", initialized: true, projects: [], bots: [], workspaceTags: [] },
      "/api/rpc/available_agents": { agents: [], templates: [] },
      "/api/rpc/runtime_status": { service: { running: true }, hc: { reachable: true } },
    }[path];
    return data ? route.fulfill({ json: data }) : route.fulfill({ status: 403, json: { error: "Unavailable" } });
  });
  await page.goto(baseUrl);
  await page.locator("#add-project-btn").waitFor();
  check("phone can create a Project without being offered Bot creation",
    await page.getByRole("button", { name: /New Bot/ }).count() === 0);
  await page.locator("#workspace-settings-button").click();
  await page.locator(".runtime-recovery-details summary").click();
  await page.getByRole("button", { name: "Refresh", exact: true }).last().waitFor();
  check("phone can inspect runtime without Worker policy or restart actions",
    await page.locator("#settings-agents, [data-action='restart-service'], [data-action='restart-hc']").count() === 0);
}, { browserSession: true });

scenario("Stage 3 multi-host combined navigation, direct jump, draft isolation, and contextual create", async (page, check) => {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.evaluate(async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const localBot = await invoke("bot_create", { name: "Ada", command: ["claude"] });
    const botState = window.__STATE__.bots.find((b) => b.id === localBot.id);
    const localProj = await invoke("project_create", { title: "Core" });
    window.__MOCK__.ask(botState.directProjectId, "Approve local plan?", ["Approve", "Hold"]);
    window.__MOCK__.setRemoteHost(
      { workspaceId: "ws-devbox", label: "Devbox", origin: "http://100.64.0.2:7761", deviceId: "dev-1", pairedAt: new Date().toISOString() },
      {
        agents: [{ id: "claude", name: "Claude Code", kind: "cli", installed: true, configured: true, command: ["claude"], readiness: "osc7501" }],
        snapshot: {
          initialized: true, home: "/srv/devbox/.tearoom", serviceError: null, workspaceTags: [],
          workerPolicy: { defaultAgent: "claude", priority: ["claude"], allowCustomCommand: false, agents: { claude: { allowed: true, model: null } } },
          bots: [{
            id: localBot.id, name: "Ada", command: ["claude"], directProjectId: botState.directProjectId,
            home: "/srv/devbox/bots/ada", purpose: "Remote lead", openAskCount: 0, unread: 0, attention: "", status: "idle", activeCount: 0,
          }],
          projects: [{
            id: localProj.id, number: 1, title: "Core", description: "Remote Core", bots: [], created: new Date().toISOString(),
            projectDir: "/srv/devbox/projects/1", filesDir: "/srv/devbox/projects/1/files",
            needsYou: [{ reason: "ask", task: "rt-1" }], joinRecipe: "",
            counts: { needsYou: 1, activeWorkers: 0, todo: 0, inProgress: 1, waiting: 0, delivered: 0, canceled: 0 },
            tasks: [{
              id: "rt-1", number: 1, projectId: localProj.id, title: "Ship release", description: "Verify prod",
              status: "in_progress", statusNote: null, tags: [], assignees: [], created: new Date().toISOString(), updated: new Date().toISOString(),
              filesDir: "/srv/devbox/tasks/1/files", joinRecipe: "", workers: { active: 0, settled: 0 }, latestActivity: null,
              needsYou: [{ reason: "ask", seq: 1 }], openAsks: [{ seq: 1, author: localBot.id, text: "Ship to prod?", options: ["Ship"] }],
            }],
          }],
        },
        directProjects: [{ id: botState.directProjectId, number: 0, title: "Ada", bots: [localBot.id], tasks: [], needsYou: [], counts: {} }],
        projectRecords: { [botState.directProjectId]: [{ scope_id: botState.directProjectId, seq: 1, author: localBot.id, at: new Date().toISOString(), content: { text: "Hello from Devbox Ada" } }] },
        taskRecords: { "rt-1": [{ scope_id: "rt-1", seq: 1, author: localBot.id, at: new Date().toISOString(), content: { text: "Ship to prod?", ask: { options: ["Ship"] }, mentions: ["owner"] } }] },
      },
    );
  });
  // Pair Devbox through Settings -> Paired servers so host registry notifies cleanly.
  await page.locator("#workspace-settings-button").click();
  await page.locator("#remote-server-invite").waitFor();
  await page.locator("#remote-server-label").fill("Devbox");
  await page.locator("#remote-server-invite").fill("http://100.64.0.2:7761/#invite=mock-token");
  await button(page, ["Connect"]).click();

  // Design guardrails on Paired servers: no legacy host-switcher chrome or loud rest-state danger buttons.
  const pairedSection = page.locator('section[aria-label="Paired servers"]');
  await pairedSection.locator(".remote-host-remove").first().waitFor();
  check("Paired servers omits legacy Switch to local / Open / Active host-switcher controls",
    (await pairedSection.getByRole("button", { name: /^Switch to local$|^Open$/ }).count()) === 0
    && (await pairedSection.locator(".state-pill.is-ready").count()) === 0);
  check("Paired servers uses quiet Remove control and keeps resting Bots silent in the rail",
    (await pairedSection.locator(".secondary.danger").count()) === 0
    && (await page.locator("#rail-bots .live-dot.is-ready").count()) === 0);

  // 1. Combined rail has no host switcher and merges Needs you, Bots, and Projects across Local and Devbox.
  await page.locator("#rail-needs").waitFor();
  check("no permanent host switcher rendered above combined rail",
    (await page.locator("#host-switcher").count()) === 0);
  check("combined Needs you lists both Local Bot ask and Devbox Task ask",
    (await page.locator('#rail-needs [data-host-key="local"]').count()) === 1
    && (await page.locator('#rail-needs [data-host-key="ws-devbox"]').count()) === 1);
  check("combined Bots lists both same-ID Ada Bots with quiet host labels",
    (await page.locator('#rail-bots [data-host-key="local"]').count()) === 1
    && (await page.locator('#rail-bots [data-host-key="ws-devbox"]').count()) === 1);

  // 2. Clicking Devbox Needs-you Task jumps directly to Devbox Project + Task Side Peek.
  await page.locator('#rail-needs [data-host-key="ws-devbox"]').click();
  await page.locator("#side-peek:not([hidden])").waitFor();
  check("clicking Devbox Needs you item jumps directly to Devbox Task Side Peek",
    (await page.locator("#peek-title").textContent()) === "Ship release"
    && (await page.locator("#side-peek .host-context-label").textContent()) === "Devbox");
  await page.keyboard.press("Escape");

  // 3. Draft isolation across identical Bot IDs on Local vs Devbox.
  await page.locator('#rail-needs [data-host-key="local"]').click();
  const editor = page.locator('[name="project_message"]');
  await editor.waitFor();
  await editor.click();
  await page.keyboard.type("Local-only unsent draft");
  await page.locator('#rail-bots [data-host-key="ws-devbox"]').click();
  await page.getByText("Hello from Devbox Ada", { exact: true }).waitFor();
  check("Local draft does not leak into same-ID Bot on Devbox",
    !(await editor.textContent()).includes("Local-only unsent draft")
    && (await page.locator(".f6-head .host-context-label").textContent()) === "Devbox");
  await page.locator('#rail-bots [data-host-key="local"]').click();
  await page.getByText("Approve local plan?", { exact: true }).first().waitFor();
  check("Local draft survives round-trip to Devbox and back",
    (await editor.textContent()).includes("Local-only unsent draft"));

  // 4. Unambiguous Task creation inside Devbox Project does NOT ask for a machine.
  await page.locator('#rail-projects [data-project-id][data-host-key="ws-devbox"]').click();
  await page.locator(".f6-head .host-context-label", { hasText: "Devbox" }).waitFor();
  await button(page, ["\\+ New Task"]).click();
  await page.locator("#task-composer").waitFor();
  check("New Task inside Devbox Project omits machine picker and shows Devbox destination",
    (await page.locator('#task-composer [name="host"]').count()) === 0
    && (await page.locator("#task-composer").textContent()).includes("Destination: Devbox"));
  await field(page, '#task-composer [name="title"]').fill("Devbox Task Two");
  await button(page, ["Create Task"]).click();
  await page.locator("#side-peek:not([hidden])").waitFor();
  check("New Task inside Devbox Project creates on Devbox and opens Side Peek",
    (await page.locator("#peek-title").textContent()) === "Devbox Task Two"
    && (await page.locator("#side-peek .host-context-label").textContent()) === "Devbox");
  await page.keyboard.press("Escape");

  // 5. Ambiguous Project creation from combined rail asks for machine and creates on chosen host.
  await page.locator("#add-project-btn").click();
  await page.locator("#project-composer").waitFor();
  check("New Project from combined rail asks for target machine",
    (await page.locator('#project-composer [aria-label="Machine"]').count()) === 1);
  await field(page, '#project-composer [name="title"]').fill("Devbox Ops");
  await button(page, ["Create Project"]).click();
  await page.locator(".project-title-trigger", { hasText: "Devbox Ops" }).waitFor();
  check("New Project creates on Devbox and navigates directly to it",
    (await page.locator(".f6-head .host-context-label").textContent()) === "Devbox");

  // 6. Ambiguous Bot creation from Settings requires explicit machine selection first.
  await page.locator("#workspace-settings-button").click();
  await page.locator(".workspace-settings").waitFor();
  await page.locator("#add-bot-btn").click();
  await page.locator("#modal-host").waitFor();
  check("New Bot from Settings asks which machine before loading agents",
    (await page.locator("#modal-host").textContent()).includes("Choose which machine should host this Bot."));
  await page.locator('#modal-host [aria-label="Machine"]').click();
  await page.getByRole("option", { name: "Devbox" }).click();
  await field(page, '#modal-host [name="bot_name"]').waitFor();
  await field(page, '#modal-host [name="bot_name"]').fill("RemoteOps");
  await button(page, ["Create Bot"]).click();
  await page.locator(".f6-head .room-title", { hasText: "RemoteOps" }).waitFor();
  check("New Bot created on Devbox navigates directly to Devbox Bot",
    (await page.locator(".f6-head .host-context-label").textContent()) === "Devbox");

  // 7. Unavailable remote host is shown in plain text in the rail while Local stays usable.
  await page.evaluate(() => window.__MOCK__.setRemoteHostError("ws-devbox", "Cannot reach http://100.64.0.2:7761"));
  await page.locator('#rail-projects [data-project-id][data-host-key="local"]').click();
  await page.locator('[data-unavailable-host="ws-devbox"]').waitFor({ timeout: 8000 });
  check("offline remote host renders visible text status in rail while Local stays usable",
    (await page.locator('[data-unavailable-host="ws-devbox"]').textContent()).includes("Devbox")
    && (await page.locator('[data-unavailable-host="ws-devbox"]').textContent()).includes("Offline")
    && (await page.locator(".project-title-trigger").textContent()) === "Core");
}, { viewport: { width: 1280, height: 820 }, colorScheme: "dark" });

scenario("Bot Direct Chat deterministic slash commands (/model, /compact, /new)", async (page, check) => {
  await openWorkspace(page);
  await createBotViaRail(page, "GLM-5.3");
  const { directId, botId } = await page.evaluate(() => ({
    directId: window.__STATE__.bots[0].directProjectId,
    botId: window.__STATE__.bots[0].id,
  }));
  await page.evaluate(([did, bid]) => {
    window.__STATE__.panels.set(`${did}:${bid}`, { live: true, state: "idle" });
  }, [directId, botId]);

  check("model badge displays configured Bot command model",
    (await page.locator("#workspace-view .bot-model-badge").textContent()).includes("Pi · GLM-5.3"));

  const composer = page.locator('[data-composer="project_message"]');
  await composer.click();
  await page.keyboard.type("/");
  await page.locator(".mention-list").waitFor();
  check("typing / opens slash command suggestions (/model, /compact, /new)",
    (await page.locator(".mention-list").textContent()).includes("/compact"));
  await page.keyboard.press("Escape");

  await composer.fill("/compact keep decisions");
  await page.locator(".project-composer button[type='submit']").click();
  await page.waitForFunction(() => window.__STATE__.calls.some((c) => c.cmd === "project_compact"));
  check("/compact dispatches project_compact without sending a chat message",
    await page.evaluate(() => {
      const compact = window.__STATE__.calls.find((c) => c.cmd === "project_compact");
      const sent = window.__STATE__.calls.some((c) => c.cmd === "project_send" && String(c.args?.text || "").includes("/compact"));
      return compact?.args?.text === "keep decisions" && !sent;
    }));

  await composer.fill("/model GLM-5.4");
  await page.locator(".project-composer button[type='submit']").click();
  await page.waitForFunction(() => document.querySelector("#workspace-view .bot-model-badge")?.textContent?.includes("GLM-5.4"));
  check("/model <name> updates Bot command, restarts live session, and updates badge",
    await page.evaluate(() => {
      const upd = window.__STATE__.calls.find((c) => c.cmd === "bot_update");
      const rst = window.__STATE__.calls.find((c) => c.cmd === "project_restart");
      return Boolean(upd?.args?.command?.includes("GLM-5.4")) && rst?.args?.confirm === true;
    }));

  await composer.fill("/new");
  await page.locator(".project-composer button[type='submit']").click();
  await page.waitForFunction(() => window.__STATE__.calls.some((c) => c.cmd === "project_new_session"));
  check("/new dispatches project_new_session",
    await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "project_new_session" && c.args?.confirm === true)));
});

const selected = scenarioFilter
  ? scenarios.filter((entry) => entry.name.toLowerCase().includes(scenarioFilter))
  : scenarios;
if (scenarioFilter && selected.length === 0) {
  server.close();
  console.error(`\nNo scenarios matched TEAROOM_BROWSER_FILTER=${JSON.stringify(scenarioFilter)}. Available:\n- ${scenarios.map((s) => s.name).join("\n- ")}`);
  process.exit(1);
}
const concurrency = Math.max(1, Number(process.env.TEAROOM_CONCURRENCY) || Math.min(4, selected.length));
const browser = await chromium.launch({ ...browserLaunch, headless: true });
try {
  let cursor = 0;
  await Promise.all(Array.from({ length: concurrency }, async () => {
    while (cursor < selected.length) {
      await runScenario(browser, selected[cursor++]);
    }
  }));
} finally {
  await browser.close().catch(() => {});
  server.close();
}
const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
if (failures.length) { console.error(`\nFailed ${failures.length} scenario(s) (${elapsed}s):\n${failures.join("\n")}`); process.exit(1); }
console.log(`\nAll decoupled desktop Format-6 browser checks passed (${passedChecks} checks across ${selected.length} scenarios in ${elapsed}s).`);
