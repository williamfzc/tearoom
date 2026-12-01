// Checked-in browser checks for Format-5 Bot onboarding, Bot Status, Project Room, Task + Comments, and terminal drawer.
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

function check(name, cond, detail = "") {
  assert.ok(cond, `${name}${detail ? ` — ${detail}` : ""}`);
  console.log(`PASS ${name}`);
}

async function runScenario(name, body) {
  const browser = await chromium.launch({ ...browserLaunch, headless: true });
  const context = await browser.newContext({ viewport: { width: 1220, height: 800 }, colorScheme: "dark" });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const errors = [];
  await context.addInitScript(() => {
    const state = {
      initialized: false,
      bots: [],
      projects: [],
      tasks: [],
      records: new Map(),
      files: new Map(),
      calls: [],
    };
    const callbacks = new Map();
    let cbSeq = 1;
    window.__STATE__ = state;
    window.__TAURI_INTERNALS__ = {
      transformCallback(fn) {
        const id = cbSeq++;
        callbacks.set(id, fn);
        return id;
      },
      async invoke(cmd, args = {}) {
        state.calls.push({ cmd, args });
        if (cmd === "available_agents") {
          return {
            agents: [
              { id: "pi", name: "Pi", installed: true, configured: true, detectedModel: "fast", command: ["pi", "--model", "fast"] },
              { id: "codex", name: "Codex", installed: true, configured: true, detectedModel: null, command: ["codex", "--no-daemon"] },
            ],
          };
        }
        if (cmd === "bot_create") {
          state.initialized = true;
          const id = `${args.name.toLowerCase()}-11112222`;
          const bot = { id, name: args.name, command: args.command, home: `/tmp/.tearoom/bots/${id}`, purpose: "Builds and tests changes.", activeCount: 0, needsYouCount: 0, tasks: [] };
          state.bots.push(bot);
          state.files.set(id, { "SOUL.md": args.soul || "# Bot\n\nBuilds.", "MEMORY.md": "# Memory\n", "AGENTS.md": "# Generated\n" });
          return bot;
        }
        if (cmd === "bot_update") {
          const bot = state.bots.find((b) => b.id === args.bot);
          if (args.name) bot.name = args.name;
          if (args.command) bot.command = args.command;
          return bot;
        }
        if (cmd === "bot_files_list") {
          const map = state.files.get(args.bot) || {};
          return { botId: args.bot, files: Object.keys(map).map((p) => ({ path: p, readonly: p === "AGENTS.md" })) };
        }
        if (cmd === "bot_file_read") {
          const map = state.files.get(args.bot) || {};
          return { path: args.path, readonly: args.path === "AGENTS.md", content: map[args.path] || "" };
        }
        if (cmd === "bot_file_write") {
          if (args.path === "AGENTS.md") throw new Error("generated instruction files are read-only");
          state.files.get(args.bot)[args.path] = args.content;
          return { saved: true };
        }
        if (cmd === "room_create") {
          const id = `${args.title.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${state.projects.length + state.tasks.length + 1}`;
          if (!args.parent) {
            const p = { id, title: args.title, roster: args.bots, coordinator: args.coordinator, created: "2026-12-01T10:00:00Z", counts: { needsYou: 0, inProgress: 0, waiting: 0, todo: 0, delivered: 0 }, active: [], history: [] };
            state.projects.push(p);
            state.records.set(id, []);
            return p;
          }
          const proj = state.projects.find((p) => p.id === args.parent);
          const task = { id, title: args.title, parentId: proj.id, parentTitle: proj.title, roster: args.bots, progress: args.assignText ? "in_progress" : "todo", waitingOn: null, outcome: null, deliverySeq: null, needsYou: true, updatedAt: "2026-12-01T10:01:00Z" };
          state.tasks.push(task);
          proj.active.push(task);
          proj.counts.needsYou += 1;
          if (args.assignText) proj.counts.inProgress += 1; else proj.counts.todo += 1;
          const recs = [];
          if (args.note || args.assignText) {
            recs.push({ room: id, seq: 1, author: "owner", at: "2026-12-01T10:01:00Z", content: args.assignText ? { text: args.assignText, mentions: args.bots } : args.note });
          }
          state.records.set(id, recs);
          return task;
        }
        if (cmd === "send_message") {
          const recs = state.records.get(args.room) || [];
          const seq = recs.length + 1;
          const content = args.progress
            ? { text: args.text, room_progress: args.progress }
            : (args.to?.length || args.replyTo ? { text: args.text, mentions: args.to, reply_to: args.replyTo ? { room: args.room, seq: 1 } : undefined } : args.text);
          const rec = { room: args.room, seq, author: "owner", at: "2026-12-01T10:02:00Z", content };
          recs.push(rec);
          const task = state.tasks.find((t) => t.id === args.room);
          if (task && args.progress) {
            task.progress = args.progress === "reopened" ? "in_progress" : args.progress;
            if (args.progress === "waiting") task.waitingOn = args.text;
            if (args.progress === "delivered") {
              task.deliverySeq = seq;
              task.outcome = args.text;
              const proj = state.projects.find((p) => p.id === task.parentId);
              proj.active = proj.active.filter((t) => t.id !== task.id);
              proj.history.push(task);
              proj.counts.delivered += 1;
            }
          }
          return rec;
        }
        if (cmd === "workspace_snapshot") {
          for (const b of state.bots) {
            b.tasks = state.tasks.filter((t) => t.roster.includes(b.id));
            b.activeCount = b.tasks.filter((t) => t.progress !== "delivered").length;
            b.needsYouCount = b.tasks.filter((t) => t.needsYou).length;
          }
          return { initialized: state.initialized, home: "/tmp/.tearoom", bots: state.bots, projects: state.projects };
        }
        if (cmd === "room_detail") {
          const task = state.tasks.find((t) => t.id === args.room);
          const proj = state.projects.find((p) => p.id === args.room);
          const r = task || proj;
          return {
            id: r.id,
            title: r.title,
            parent: task ? task.parentId : null,
            parentTitle: task ? task.parentTitle : null,
            roster: r.roster.map((id) => ({ id, name: state.bots.find((b) => b.id === id)?.name || id, purpose: "Builds" })),
            coordinator: proj ? proj.coordinator : null,
            progress: task ? task.progress : null,
            waitingOn: task ? task.waitingOn : null,
            deliverySeq: task ? task.deliverySeq : null,
            outcome: task ? task.outcome : null,
            filesDir: `/tmp/.tearoom/rooms/${r.id}/files`,
            files: [],
            copyLink: `tearoom read --room ${r.id}`,
            unresolvedDeliveries: [],
          };
        }
        if (cmd === "room_records") {
          const all = state.records.get(args.room) || [];
          return { records: all.filter((r) => r.seq > (args.after || 0)) };
        }
        if (cmd === "panel_info") {
          return { panel: "tr-demo", live: true, status: "blocked", reason: "permission", activity: "Trust folder?", directory: "/tmp/.tearoom/bots/pi-11112222", command: ["pi"], deliveryState: "unknown", deliverySeq: 1, deliveryError: "Blocked on trust prompt" };
        }
        if (cmd === "attach_panel") return { session: 1, panel: "tr-demo" };
        if (cmd === "detach_panel" || cmd === "terminal_resize" || cmd === "terminal_write" || cmd === "room_files_open") return {};
        return {};
      },
    };
  });

  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  try {
    await body(page);
    check(`${name}: zero page errors`, errors.length === 0, errors.join("; "));
  } catch (err) {
    failures.push(`${name}: ${err.message}`);
    console.error(`FAIL ${name}: ${err.message}`);
  } finally {
    await browser.close();
  }
}

await runScenario("onboarding -> bot status -> project -> task + comments -> drawer", async (page) => {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#onboarding:not([hidden])");
  check("first-run shows Bot onboarding", await page.locator("#onboarding h1").textContent() === "Set up your team of Bots");

  await page.locator("#onboarding button[type='submit']").click();
  await page.waitForSelector("#app:not([hidden])");
  check("Bot Status page opens after Bot creation", (await page.locator("#bot-page .room-title").textContent()) === "pi");

  // Edit MEMORY.md inside Files & Config tab.
  await page.getByRole("button", { name: "Files & Config" }).click();
  await page.getByRole("button", { name: "MEMORY.md" }).click();
  await page.getByRole("button", { name: "Save file" }).click();

  // Create Project Room & New Task via @ mention.
  await page.locator("#empty-create-project, #add-project-btn").first().click();
  await page.locator("#empty-workspace input").fill("Tearoom");
  await page.locator("#empty-workspace button[type='submit']").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Project Room opens", (await page.locator("#project-view .room-title").textContent()) === "Tearoom");

  await page.locator("#new-task-btn").click();
  await page.waitForSelector("#task-composer:not([hidden])");
  await page.locator("#task-composer input").fill("Ship SQLite");
  await page.locator("#task-composer textarea").fill("Implement store @");
  await page.waitForSelector("#new-task-mentions:not([hidden])");
  await page.locator("#new-task-mentions li").first().click();
  await page.getByRole("button", { name: "Assign" }).click();

  await page.waitForSelector("#room-view:not([hidden])");
  check("Task + Comments view opens without chat bubbles", (await page.locator("#room-view .comment-card").count()) === 1);

  // Open terminal drawer from roster pill and verify Needs you status.
  await page.locator("#room-view .roster-pill").first().click();
  await page.waitForSelector("#drawer:not([hidden])");
  check("Drawer surfaces Needs you guidance", (await page.locator("#drawer-feedback").textContent()).includes("Blocked on trust prompt"));
  await page.locator("#drawer-close").click();

  // Mark delivered and check History grouping.
  await page.getByRole("button", { name: "Mark delivered" }).click();
  check("Task moves to History in rail", (await page.locator("#rail-projects .rail-subhead", { hasText: "History" }).count()) === 1);
});

server.close();
if (failures.length) {
  console.error(`\nFailed ${failures.length} check(s):\n${failures.join("\n")}`);
  process.exit(1);
}
console.log("\nAll desktop browser checks passed.");
