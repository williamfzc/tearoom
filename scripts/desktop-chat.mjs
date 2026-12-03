// Checked-in browser checks for Format-5 Bot onboarding, Bot Status, Project Room, Task + Comments, Participants, and terminal drawer.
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
  const context = await browser.newContext({ viewport: { width: 1280, height: 820 }, colorScheme: "dark" });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const errors = [];
  await context.addInitScript(() => {
    const state = { initialized: false, seq: 0, bots: [], projects: [], tasks: [], records: new Map(), files: new Map(), calls: [] };
    const callbacks = new Map();
    let cbSeq = 1;
    const cliBadgeOf = (cmd = []) => {
      if (!cmd.length) return "";
      const tool = cmd[0].split("/").pop();
      const idx = cmd.indexOf("--model");
      return idx >= 0 && cmd[idx + 1] ? `${tool} · ${cmd[idx + 1]}` : tool;
    };
    const syncProjCounts = (proj) => {
      proj.counts = {
        needsYou: proj.active.filter((t) => t.needsYou).length,
        inProgress: proj.active.filter((t) => t.progress === "in_progress").length,
        waiting: proj.active.filter((t) => t.progress === "waiting").length,
        todo: proj.active.filter((t) => t.progress === "todo").length,
        delivered: proj.history.filter((t) => t.progress === "delivered").length,
        canceled: proj.history.filter((t) => t.progress === "canceled").length,
      };
      proj.needsYou = proj.counts.needsYou > 0 || Boolean(proj.ownerAskSeq);
    };
    window.__STATE__ = state;
    window.__TAURI_INTERNALS__ = {
      transformCallback(fn) { const id = cbSeq++; callbacks.set(id, fn); return id; },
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
          const bot = { id, name: args.name, command: args.command, cliBadge: cliBadgeOf(args.command), home: `/tmp/.tearoom/bots/${id}`, purpose: "Builds and verifies changes.", activeCount: 0, needsYouCount: 0, tasks: [] };
          state.bots.push(bot);
          state.files.set(id, { "SOUL.md": args.soul || "# Bot\n\nBuilds.", "MEMORY.md": "# Memory\n", "AGENTS.md": "# Generated\n" });
          return bot;
        }
        if (cmd === "bot_update") {
          const bot = state.bots.find((b) => b.id === args.bot);
          if (args.name) bot.name = args.name;
          if (args.command) { bot.command = args.command; bot.cliBadge = cliBadgeOf(args.command); }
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
          const title = (args.title || "").trim() || String(args.note || args.assignText || "Untitled").split(/[\n.]/)[0];
          const number = ++state.seq;
          const id = `${title.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${number}`;
          const tags = [...new Set((args.tags || []).map((t) => t.trim().toLowerCase()).filter(Boolean))].sort();
          if (!args.parent) {
            const p = { id, number, title, tags, roster: args.bots, coordinator: args.coordinator, ownerAskSeq: null, needsYou: false, created: "2026-12-01T10:00:00Z", counts: { needsYou: 0, inProgress: 0, waiting: 0, todo: 0, delivered: 0, canceled: 0 }, active: [], history: [] };
            state.projects.push(p);
            state.records.set(id, []);
            return p;
          }
          const proj = state.projects.find((p) => p.id === args.parent);
          const task = { id, number, title, parentId: proj.id, parentTitle: proj.title, tags, roster: args.bots, progress: args.assignText ? "in_progress" : "todo", waitingOn: null, outcome: null, deliverySeq: null, ownerAskSeq: null, needsYou: true, updatedAt: new Date().toISOString() };
          state.tasks.push(task);
          proj.active.push(task);
          syncProjCounts(proj);
          const recs = [];
          if (args.note || args.assignText) {
            recs.push({ room: id, seq: 1, author: "owner", at: new Date().toISOString(), content: args.assignText ? { text: args.assignText, mentions: args.bots } : args.note });
          }
          state.records.set(id, recs);
          return task;
        }
        if (cmd === "room_update") {
          const r = state.tasks.find((t) => t.id === args.room) || state.projects.find((p) => p.id === args.room);
          if (args.title) r.title = args.title.trim();
          for (const id of args.addBots || []) if (!r.roster.includes(id)) r.roster.push(id);
          for (const id of args.removeBots || []) if (r.roster.length > 1) r.roster = r.roster.filter((x) => x !== id);
          if (args.coordinator !== null && args.coordinator !== undefined) r.coordinator = args.coordinator || null;
          const tSet = new Set(r.tags || []);
          for (const tg of args.addTags || []) tSet.add(tg.trim().toLowerCase());
          for (const tg of args.removeTags || []) tSet.delete(tg.trim().toLowerCase());
          r.tags = [...tSet].sort();
          return r;
        }
        if (cmd === "room_restart") {
          return { ok: true, room: args.room, bot: args.bot };
        }
        if (cmd === "room_file_preview") {
          if (args.file === "demo.svg") return { kind: "image", file: args.file, mime: "image/svg+xml", dataUrl: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHdpZHRoPScxMjAnIGhlaWdodD0nNjAnPjxyZWN0IHdpZHRoPScxMjAnIGhlaWdodD0nNjAnIGZpbGw9JyNEOTc3NTcnLz48L3N2Zz4=" };
          if (args.file === "walkthrough.html") return { kind: "html", file: args.file, html: "<!doctype html><html><body><h2>Walkthrough</h2></body></html>" };
          return { kind: "unsupported", file: args.file, size: 12 };
        }
        if (cmd === "send_message") {
          const recs = state.records.get(args.room) || [];
          const seq = recs.length + 1;
          const content = args.progress
            ? { text: args.text, room_progress: args.progress }
            : (args.to?.length || args.replyTo ? { text: args.text, mentions: args.to, reply_to: args.replyTo ? { room: args.room, seq: 1 } : undefined } : args.text);
          const author = args.author || "owner";
          const rec = { room: args.room, seq, author, at: new Date().toISOString(), content };
          recs.push(rec);
          const task = state.tasks.find((t) => t.id === args.room);
          if (task) {
            if ((args.to || []).includes("@owner") || (args.to || []).includes("owner")) { task.ownerAskSeq = seq; task.needsYou = true; }
            else if (author === "owner") { task.ownerAskSeq = null; }
            if (args.progress) {
              task.progress = args.progress === "reopened" ? "in_progress" : args.progress;
              if (args.progress === "waiting") task.waitingOn = args.text;
              const proj = state.projects.find((p) => p.id === task.parentId);
              if (args.progress === "delivered" || args.progress === "canceled") {
                if (args.progress === "delivered") { task.deliverySeq = seq; task.outcome = args.text; }
                task.needsYou = false;
                proj.active = proj.active.filter((t) => t.id !== task.id);
                if (!proj.history.some((t) => t.id === task.id)) proj.history.push(task);
              } else {
                proj.history = proj.history.filter((t) => t.id !== task.id);
                if (!proj.active.some((t) => t.id === task.id)) proj.active.push(task);
              }
              syncProjCounts(proj);
            }
          }
          return rec;
        }
        if (cmd === "workspace_snapshot") {
          for (const b of state.bots) {
            b.tasks = state.tasks.filter((t) => t.roster.includes(b.id));
            b.activeCount = b.tasks.filter((t) => t.progress !== "delivered" && t.progress !== "canceled").length;
            b.needsYouCount = b.tasks.filter((t) => t.needsYou).length;
          }
          const allTags = [...new Set([...state.projects, ...state.tasks].flatMap((r) => r.tags || []))].sort();
          return { initialized: state.initialized, home: "/tmp/.tearoom", workspaceTags: allTags, bots: state.bots, projects: state.projects };
        }
        if (cmd === "room_detail") {
          const task = state.tasks.find((t) => t.id === args.room);
          const proj = state.projects.find((p) => p.id === args.room);
          const r = task || proj;
          const allTags = [...new Set([...state.projects, ...state.tasks].flatMap((x) => x.tags || []))].sort();
          return {
            id: r.id, number: r.number, title: r.title, tags: r.tags || [], workspaceTags: allTags,
            parent: task ? task.parentId : null, parentTitle: task ? task.parentTitle : null,
            roster: r.roster.map((id) => {
              const b = state.bots.find((x) => x.id === id);
              return { id, name: b?.name || id, purpose: "Builds", cliBadge: b?.cliBadge || "" };
            }),
            coordinator: proj ? proj.coordinator : null,
            progress: task ? task.progress : null, waitingOn: task ? task.waitingOn : null,
            deliverySeq: task ? task.deliverySeq : null, outcome: task ? task.outcome : null,
            ownerAskSeq: task ? task.ownerAskSeq : null, needsYou: Boolean(r.needsYou),
            filesDir: `/tmp/.tearoom/rooms/${r.id}/files`, files: task ? ["report.md", "demo.svg", "walkthrough.html"] : [],
            copyLink: `tearoom read --room #${r.number}`,
            unresolvedDeliveries: task && task.needsYou && !task.ownerAskSeq ? [{ seq: 1, botId: r.roster[0], error: "Blocked on trust prompt" }] : [],
          };
        }
        if (cmd === "room_records") {
          const all = state.records.get(args.room) || [];
          return { records: all.filter((r) => r.seq > (args.after || 0)) };
        }
        if (cmd === "panel_info") {
          return { panel: "tr-demo", live: true, status: "blocked", reason: "permission", activity: "Trust folder?", directory: "/tmp/.tearoom/bots/pi-11112222", command: ["pi", "--model", "fast"], deliveryState: "unknown", deliverySeq: 1, deliveryError: "Blocked on trust prompt" };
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

await runScenario("onboarding -> bot status -> project -> task + comments -> participants -> drawer", async (page) => {
  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#onboarding:not([hidden])");
  check("first-run shows Bot onboarding", await page.locator("#onboarding h1").textContent() === "Set up your team of Bots");
  const cmdText = await page.locator("#onboarding textarea[name='launch_command']").inputValue();
  check("onboarding formats shell command cleanly", cmdText === "pi --model fast", cmdText);

  await page.locator("#onboarding button[type='submit']").click();
  await page.waitForSelector("#app:not([hidden])");
  check("Bot Status page opens after Bot creation", (await page.locator("#bot-page .room-title").textContent()) === "pi");
  check("Bot Status zero-project bridge invites creating Project", (await page.locator("#bot-page").getByRole("button", { name: "Create Project Room" }).count()) === 1);

  await page.getByRole("button", { name: "Memory & Config" }).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("Bot Memory & Config opens in Side Peek sheet", (await page.locator("#side-peek .peek-head").textContent()).includes("Memory & Config"));
  await page.locator("#side-peek").getByRole("button", { name: "MEMORY.md" }).click();
  await page.locator("#side-peek").getByRole("button", { name: "Save file" }).click();
  check("Delete Bot uses two-step arming", (await page.locator("#side-peek").getByRole("button", { name: "Delete Bot" }).count()) === 1);
  await page.keyboard.press("Escape");
  check("Escape closes Bot Memory & Config Side Peek", await page.locator("#side-peek").isHidden());

  await page.getByRole("button", { name: "Create Project Room" }).click();
  await page.waitForSelector("#project-composer:not([hidden])");
  await page.locator("#project-composer input").fill("Tearoom");
  await page.locator("#project-composer button[type='submit']").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Project Room opens", (await page.locator("#project-view .room-title").textContent()) === "Tearoom");

  await page.locator("#new-task-btn").click();
  await page.waitForSelector("#task-composer:not([hidden])");
  await page.locator("#task-composer input[name='task_title']").fill("Ship SQLite");
  await page.locator("#task-composer input[name='task_tags']").fill("storage, v2");
  await page.locator("#task-composer textarea").fill("Implement store @");
  await page.waitForSelector("#new-task-mentions:not([hidden])");
  await page.locator("#new-task-mentions li").first().click();
  await page.getByRole("button", { name: "Assign" }).click();

  await page.waitForSelector("#room-view:not([hidden])");
  check("Room header shows #number and tags", (await page.locator("#room-view .room-number").textContent()) === "#2" && (await page.locator("#room-view .tag-pill").count()) === 2);
  check("Task + Comments renders record #1 once without duplication", (await page.locator("#room-view .comment-card").count()) === 1);
  check("Room files strip renders report.md and previewable chips", (await page.locator("#room-view .file-chip", { hasText: "report.md" }).count()) === 1);

  // Inline title edit + tag add via + Tag.
  await page.locator("#room-view .editable-title").click();
  await page.locator("#room-view .title-edit-input").fill("Ship SQLite WAL");
  await page.locator("#room-view .title-edit-input").press("Enter");
  check("Inline title rename updates Room title", (await page.locator("#room-view .room-title").textContent()) === "Ship SQLite WAL");
  await page.locator("#room-view .tag-add-btn").click();
  await page.locator("#room-view .tag-input").fill("urgent");
  await page.locator("#room-view .tag-input").press("Enter");
  check("Inline tag add attaches urgent tag", (await page.locator("#room-view .tag-pill", { hasText: "urgent" }).count()) === 1);
  await page.locator("#room-view .tag-editor button").click();

  // Inline SVG + sandboxed HTML walkthrough previews.
  await page.locator("#room-view .preview-chip", { hasText: "demo.svg" }).click();
  await page.waitForSelector("#room-view img.preview-image");
  await page.locator("#room-view .preview-chip", { hasText: "walkthrough.html" }).click();
  await page.waitForSelector("#room-view iframe.preview-html-frame");
  check("HTML walkthrough uses sandboxed iframe", (await page.locator("#room-view .room-preview-host iframe.preview-html-frame").getAttribute("sandbox")) === "");
  const frameBox = await page.locator("#room-view .room-preview-host iframe.preview-html-frame").boundingBox();
  check("HTML walkthrough expands full-width below Room files strip", Boolean(frameBox && frameBox.width >= 500), JSON.stringify(frameBox));

  check("Composer auto-selects default Bot without typing @", (await page.locator("#room-view button.send").textContent()) === "Send" && (await page.locator("#room-view button.send").getAttribute("aria-label")) === "Send to @pi" && (await page.locator("#room-view button.send-assign").count()) === 0);
  await page.locator("#room-view .address-chip.default-chip").click();
  check("Dismissing default chip switches composer to quiet note", (await page.locator("#room-view button.send").getAttribute("aria-label")) === "Send");
  await page.locator("#room-view #text").fill("Check status @");
  await page.waitForSelector("#room-view .mention-options:not([hidden])");
  await page.locator("#room-view .mention-options li").first().click();
  check("Explicit @ mention re-targets @pi cleanly", (await page.locator("#room-view button.send").getAttribute("aria-label")) === "Send to @pi");

  await page.locator("#room-view").getByRole("button", { name: "Participants" }).click();
  check("Participants panel opens inline", (await page.locator("#room-view").getByRole("button", { name: "Done" }).count()) === 1);
  await page.locator("#room-view").getByRole("button", { name: "Done" }).click();

  await page.locator("#room-view .roster-pill").first().click();
  await page.waitForSelector("#drawer:not([hidden])");
  check("Drawer surfaces Needs you guidance", (await page.locator("#drawer-feedback").textContent()).includes("Blocked on trust prompt"));
  await page.locator("#drawer-restart").click();
  const restarted = await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "room_restart"));
  check("Drawer Fresh restart calls room_restart IPC", restarted);
  if (process.env.TEAROOM_SHOTS) {
    await page.waitForTimeout(200);
    await page.screenshot({ path: "/tmp/tearoom-dark.png" });
    await page.emulateMedia({ colorScheme: "light" });
    await page.waitForTimeout(250);
    await page.screenshot({ path: "/tmp/tearoom-light.png" });
    await page.emulateMedia({ colorScheme: "dark" });
    await page.waitForTimeout(200);
  }
  await page.locator("#drawer-close").click();

  // Duplicate as sibling task (optional title left blank) & Cancel task flow.
  await page.locator("#room-view summary[aria-label='Room actions']").click();
  await page.getByRole("button", { name: "Duplicate as sibling task" }).click();
  await page.waitForSelector("#task-composer:not([hidden])");
  await page.locator("#task-composer input[name='task_title']").fill("");
  await page.getByRole("button", { name: "Save as To do" }).click();
  await page.waitForSelector("#room-view:not([hidden])");
  check("Blank title derives starter title from brief", (await page.locator("#room-view .room-title").textContent()).includes("Implement store"));

  await page.locator("#room-view .status-trigger").click();
  await page.getByRole("button", { name: "⊘ Cancel task…" }).click();
  await page.getByRole("button", { name: "Confirm cancel task" }).click();
  check("Canceled task moves to collapsible History in rail", (await page.locator("#rail-projects .rail-history summary", { hasText: "History (1)" }).count()) === 1);

  // Project filter bar by tag & keyword, Side Peek slide-over card, Expand (pins tab), and Esc layering.
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Single-click navigation keeps VS Code preview tab collapsed until pinned", await page.locator("#open-tabs").isHidden());
  await page.locator("#project-view .filter-select").first().selectOption("urgent");
  check("Project tag filter narrows visible tasks", (await page.locator("#project-view .hairline-row").count()) === 1);
  await page.locator("#project-view .filter-search").fill("#2");
  check("Project search matches #number", (await page.locator("#project-view .hairline-row").count()) === 1);

  // Clicking a task row slides out the Layer-1 Floating Task Side Peek without leaving Project view.
  await page.locator("#project-view .hairline-row").first().click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("Clicking task row slides out Task Side Peek beside list", (await page.locator("#project-view").isVisible()) && (await page.locator("#side-peek .room-number").textContent()) === "#2");
  check("Peeked row keeps selected highlight", (await page.locator("#project-view .hairline-row.selected").count()) === 1);
  await page.locator("#side-peek button[aria-label='Open Bot terminal']").click();
  await page.waitForSelector("#drawer:not([hidden])");
  check("Layer-2 Terminal Side Peek dims workspace behind it", await page.locator("#app.drawer-open").count() === 1);
  await page.keyboard.press("Escape");
  check("First Escape closes Layer-2 terminal while keeping Layer-1 Side Peek open", (await page.locator("#drawer").isHidden()) && (await page.locator("#side-peek").isVisible()));
  await page.locator("#side-peek button[aria-label='Expand task']").click();
  await page.waitForSelector("#room-view:not([hidden])");
  check("Expand button promotes Side Peek to full Task view and pins tab", (await page.locator("#side-peek").isHidden()));
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Pinned tab + preview tab appear together in tab strip", (await page.locator("#open-tabs:not([hidden]) .open-tab").count()) === 2);

  // Direct message on Bot Home starts a conversation without filling out any task form.
  await page.locator("#rail-bots button[data-bot-id]").first().click();
  await page.waitForSelector("#bot-page:not([hidden])");
  await page.locator("#bot-direct-input").fill("Run quick health check");
  await page.locator("#bot-direct-input").press("Enter");
  await page.waitForSelector("#side-peek:not([hidden]) #side-peek-room .comment-card");
  check("Direct message on Bot Home starts task in Side Peek without forms", (await page.locator("#side-peek .room-title").textContent()).includes("Run quick health check"));
  await page.keyboard.press("Escape");
  await page.locator("#rail-projects button[data-room-id]").first().click();
  await page.waitForSelector("#project-view:not([hidden])");

  await page.locator("#rail-bots .rail-bot-toggle").first().click();
  check("Bot rail toggle expands active tasks inline", (await page.locator("#rail-bots .rail-bot-tasks .rail-task").count()) >= 1);
  await page.locator("#rail-search").fill("#2");
  check("Global rail search filters matching tasks", (await page.locator("#rail-projects .rail-task").count()) === 1);
  await page.locator("#rail-search").fill("");

  // Switching to New task closes any open terminal drawer.
  await page.locator("#project-view .roster-pill").first().click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.locator("#new-task-btn").click();
  await page.waitForSelector("#task-composer:not([hidden])");
  check("Navigating to New task closes stale terminal drawer", await page.locator("#drawer").isHidden());
});

server.close();
if (failures.length) {
  console.error(`\nFailed ${failures.length} check(s):\n${failures.join("\n")}`);
  process.exit(1);
}
console.log("\nAll desktop browser checks passed.");
