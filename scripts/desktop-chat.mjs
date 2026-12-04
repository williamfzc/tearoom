// Checked-in browser checks over mocked IPC: Bot onboarding, Bot page (direct chat, tasks, config), Project Room, Task + Comments with asks and delivery adjudication, and the terminal drawer.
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
  const debug = Boolean(process.env.TEAROOM_DEBUG);
  // Rejected polling promises are swallowed by the app on purpose; surface them when debugging.
  await context.addInitScript(() => {
    window.addEventListener("unhandledrejection", (e) => console.error("UNHANDLED", String(e.reason?.stack || e.reason)));
  });
  await context.addInitScript(() => {
    // Mirrors the desktop IPC contract: needsYou is a list of reasons, openAsks the
    // asks still waiting for the owner, and a Bot's direct Room hangs off the Bot.
    const state = {
      initialized: false, seq: 0, bots: [], projects: [], tasks: [], direct: new Map(),
      records: new Map(), files: new Map(), calls: [],
      panel: { panel: "tr-demo", live: true, status: "blocked", reason: "permission", activity: "Trust folder?", directory: "/tmp/.tearoom/bots/pi-11112222", command: ["pi", "--model", "fast"], deliveryState: "unknown", deliverySeq: 1, deliveryError: "Blocked on trust prompt" },
    };
    const callbacks = new Map();
    let cbSeq = 1;
    const cliBadgeOf = (cmd = []) => {
      if (!cmd.length) return "";
      const tool = cmd[0].split("/").pop();
      const idx = cmd.indexOf("--model");
      return idx >= 0 && cmd[idx + 1] ? `${tool} · ${cmd[idx + 1]}` : tool;
    };
    const projOf = (task) => state.projects.find((p) => p.id === task.parentId);
    const syncProjCounts = (proj) => {
      proj.counts = {
        needsYou: proj.active.filter((t) => t.needsYou.length).length,
        inProgress: proj.active.filter((t) => t.progress === "in_progress").length,
        waiting: proj.active.filter((t) => t.progress === "waiting").length,
        todo: proj.active.filter((t) => t.progress === "todo").length,
        delivered: proj.history.filter((t) => t.progress === "delivered").length,
        canceled: proj.history.filter((t) => t.progress === "canceled").length,
      };
    };
    const setReason = (task, reason, on) => {
      task.needsYou = on ? [...new Set([...task.needsYou, reason])] : task.needsYou.filter((r) => r !== reason);
      syncProjCounts(projOf(task));
    };
    const recsOf = (roomId) => {
      if (!state.records.has(roomId)) state.records.set(roomId, []);
      return state.records.get(roomId);
    };
    const findRoom = (ref) => state.tasks.find((t) => t.id === ref)
      || state.projects.find((p) => p.id === ref)
      || [...state.direct.values()].find((d) => d.id === ref);
    const allTags = () => [...new Set([...state.projects, ...state.tasks].flatMap((r) => r.tags || []))].sort();
    window.__STATE__ = state;
    // Test hooks stand in for Records and states only a Bot or the runtime can write.
    window.__MOCK__ = {
      ask(roomId, text, options = []) {
        const task = state.tasks.find((t) => t.id === roomId);
        const seq = recsOf(roomId).push({ room: roomId, seq: recsOf(roomId).length + 1, author: task.roster[0], at: new Date().toISOString(), content: { text, mentions: ["owner"], ask: { options } } });
        task.openAsks = [...(task.openAsks || []), { seq, author: task.roster[0], text, options }];
        task.askText = text;
        setReason(task, "ask", true);
        return seq;
      },
      note(roomId, author, text) {
        recsOf(roomId).push({ room: roomId, seq: recsOf(roomId).length + 1, author, at: new Date().toISOString(), content: text });
      },
      setUnknown(roomId, list) {
        const task = state.tasks.find((t) => t.id === roomId);
        task.unresolved = list;
        setReason(task, "unknown", list.length > 0);
      },
      childEvent(taskId, progress, sourceSeq) {
        const task = state.tasks.find((t) => t.id === taskId);
        const proj = projOf(task);
        const recs = recsOf(proj.id);
        recs.push({ room: proj.id, seq: recs.length + 1, author: "tearoom", at: new Date().toISOString(), content: { type: "child_progress", child_room: task.id, child_number: task.number, child_title: task.title, source_seq: sourceSeq, progress, text: `${task.title}: ${progress}` } });
      },
      block(roomId, on) {
        setReason(state.tasks.find((t) => t.id === roomId), "blocked", on);
      },
      setPanel(info) { state.panel = info; },
    };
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
          const bot = { id, name: args.name, command: args.command, cliBadge: cliBadgeOf(args.command), home: `/tmp/.tearoom/bots/${id}`, purpose: "Builds and verifies changes.", activeCount: 0, needsYouCount: 0, tasks: [], directRoom: null };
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
        if (cmd === "bot_direct_room") {
          // Lookup-or-create, as `room create --direct --bot` does.
          const bot = state.bots.find((b) => b.id === args.bot);
          if (state.direct.has(bot.id)) return state.direct.get(bot.id);
          const room = { id: `direct-${bot.name.toLowerCase()}-${state.seq + 1}`, number: ++state.seq, kind: "direct", title: bot.name, roster: [bot.id], needsYou: [] };
          state.direct.set(bot.id, room);
          bot.directRoom = { id: room.id, number: room.number };
          recsOf(room.id);
          return room;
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
            const p = { id, number, title, tags, roster: args.bots, coordinator: args.coordinator, ownerAskSeq: null, needsYou: [], created: "2026-12-01T10:00:00Z", counts: { needsYou: 0, inProgress: 0, waiting: 0, todo: 0, delivered: 0, canceled: 0 }, active: [], history: [] };
            state.projects.push(p);
            recsOf(id);
            return p;
          }
          const proj = state.projects.find((p) => p.id === args.parent);
          const task = { id, number, title, parentId: proj.id, parentTitle: proj.title, tags, roster: args.bots, progress: args.assignText ? "in_progress" : "todo", waitingOn: null, outcome: null, deliverySeq: null, askText: null, openAsks: [], needsYou: [], unresolved: [], updatedAt: new Date().toISOString() };
          state.tasks.push(task);
          proj.active.push(task);
          syncProjCounts(proj);
          const recs = recsOf(id);
          if (args.note || args.assignText) {
            recs.push({ room: id, seq: 1, author: "owner", at: new Date().toISOString(), content: args.assignText ? { text: args.assignText, mentions: args.bots } : args.note });
          }
          return task;
        }
        if (cmd === "room_update") {
          const r = findRoom(args.room);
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
        if (cmd === "delivery_resolve") {
          const task = state.tasks.find((t) => t.id === args.room);
          task.unresolved = (task.unresolved || []).filter((d) => !(d.seq === args.seq && d.botId === args.bot));
          setReason(task, "unknown", task.unresolved.length > 0);
          return null;
        }
        if (cmd === "room_file_preview") {
          if (args.file === "demo.svg") return { kind: "image", file: args.file, mime: "image/svg+xml", dataUrl: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHdpZHRoPScxMjAnIGhlaWdodD0nNjAnPjxyZWN0IHdpZHRoPScxMjAnIGhlaWdodD0nNjAnIGZpbGw9JyNEOTc3NTcnLz48L3N2Zz4=" };
          if (args.file === "walkthrough.html") return { kind: "html", file: args.file, html: "<!doctype html><html><body><h2>Walkthrough</h2></body></html>" };
          return { kind: "unsupported", file: args.file, size: 12 };
        }
        if (cmd === "send_message") {
          const recs = recsOf(args.room);
          const seq = recs.length + 1;
          const replySeq = args.replyTo ? Number(args.replyTo.split("#")[1]) : null;
          const content = args.progress
            ? { text: args.text, room_progress: args.progress }
            : (args.to?.length || replySeq
              ? { text: args.text, mentions: args.to || [], ...(replySeq ? { reply_to: { room: args.room, seq: replySeq } } : {}) }
              : args.text);
          const author = args.author || "owner";
          const rec = { room: args.room, seq, author, at: new Date().toISOString(), content };
          recs.push(rec);
          const task = state.tasks.find((t) => t.id === args.room);
          if (task) {
            // An ask addressed to the owner clears per reference; an unreferenced owner reply clears the latest.
            if (author !== "owner" && (args.to || []).includes("owner")) {
              task.openAsks = [...task.openAsks, { seq, author, text: args.text, options: [] }];
              task.askText = args.text;
              setReason(task, "ask", true);
            } else if (author === "owner") {
              task.openAsks = replySeq ? task.openAsks.filter((a) => a.seq !== replySeq) : task.openAsks.slice(0, -1);
              task.askText = task.openAsks.at(-1)?.text || null;
              setReason(task, "ask", task.openAsks.length > 0);
            }
            if (args.progress) {
              task.progress = args.progress === "reopened" ? "in_progress" : args.progress;
              if (args.progress === "waiting") task.waitingOn = args.text;
              const proj = projOf(task);
              if (args.progress === "delivered" || args.progress === "canceled") {
                if (args.progress === "delivered") { task.deliverySeq = seq; task.outcome = args.text; }
                task.openAsks = [];
                task.askText = null;
                setReason(task, "ask", false);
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
            b.needsYouCount = b.tasks.filter((t) => t.needsYou.length).length;
            b.directRoom = state.direct.has(b.id) ? (({ id, number }) => ({ id, number }))(state.direct.get(b.id)) : null;
          }
          return { initialized: state.initialized, home: "/tmp/.tearoom", workspaceTags: allTags(), bots: state.bots, projects: state.projects };
        }
        if (cmd === "room_detail") {
          const r = findRoom(args.room);
          const task = state.tasks.includes(r) ? r : null;
          const proj = state.projects.includes(r) ? r : null;
          return {
            id: r.id, number: r.number, title: r.title, kind: r.kind || "project", tags: r.tags || [], workspaceTags: allTags(),
            parent: task ? task.parentId : null, parentTitle: task ? task.parentTitle : null,
            roster: r.roster.map((id) => {
              const b = state.bots.find((x) => x.id === id);
              return { id, name: b?.name || id, purpose: "Builds", cliBadge: b?.cliBadge || "" };
            }),
            coordinator: proj ? proj.coordinator : null,
            progress: task ? task.progress : null, waitingOn: task ? task.waitingOn : null,
            deliverySeq: task ? task.deliverySeq : null, outcome: task ? task.outcome : null,
            openAsks: task ? task.openAsks : [],
            needsYou: r.needsYou || [],
            filesDir: `/tmp/.tearoom/rooms/${r.id}/files`, files: task ? ["report.md", "demo.svg", "walkthrough.html"] : [],
            copyLink: `tearoom read --room #${r.number}`,
            unresolvedDeliveries: task ? task.unresolved || [] : [],
          };
        }
        if (cmd === "room_records") {
          const all = recsOf(args.room);
          return { records: all.filter((r) => r.seq > (args.after || 0)) };
        }
        if (cmd === "panel_info") {
          return state.panel;
        }
        if (cmd === "attach_panel") return { session: 1, panel: "tr-demo" };
        if (cmd === "detach_panel" || cmd === "terminal_resize" || cmd === "terminal_write" || cmd === "room_files_open") return {};
        return {};
      },
    };
  });

  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (debug && m.type() === "error") console.log(`   console.error ${m.text()}`); });
  try {
    await body(page);
    check(`${name}: zero page errors`, errors.length === 0, errors.join("; "));
  } catch (err) {
    failures.push(`${name}: ${err.message}`);
    console.error(`FAIL ${name}: ${err.message}`);
    if (debug) {
      const rows = await page.locator(".view-pane:not([hidden]) .hairline-row").allTextContents().catch(() => []);
      console.log("   visible rows:", JSON.stringify(rows));
      console.log("   last calls:", JSON.stringify(await page.evaluate(() => window.__STATE__?.calls.slice(-6)).catch(() => null)));
      console.log("   pane text:", (await page.locator(".view-pane:not([hidden])").innerText().catch(() => "")).slice(0, 400));
      console.log("   first task:", JSON.stringify(await page.evaluate(() => {
        const t = window.__STATE__?.tasks?.[0];
        return t ? { needsYou: t.needsYou, askText: t.askText, progress: t.progress } : null;
      }).catch(() => null)));
    }
  } finally {
    await browser.close();
  }
}

await runScenario("onboarding -> bot chat/config/tasks -> project -> task asks + adjudication -> drawer -> direct chat", async (page) => {
  const callsOf = (cmd) => page.evaluate((c) => window.__STATE__.calls.filter((x) => x.cmd === c), cmd);
  // Stand in for what only a Bot or the runtime can write.
  const mock = (fn, args) => page.evaluate(([f, a]) => window.__MOCK__[f](...a), [fn, args]);

  await page.goto(baseUrl, { waitUntil: "networkidle" });
  await page.waitForSelector("#onboarding:not([hidden])");
  check("first-run shows Bot onboarding", await page.locator("#onboarding h1").textContent() === "Set up your team of Bots");
  const cmdText = await page.locator("#onboarding textarea[name='launch_command']").inputValue();
  check("onboarding formats shell command cleanly", cmdText === "pi --model fast", cmdText);

  await page.locator("#onboarding button[type='submit']").click();
  await page.waitForSelector("#app:not([hidden])");
  check("Bot page opens on the Chat tab after Bot creation", (await page.locator("#bot-page .tab-btn[data-tab='chat']").getAttribute("aria-selected")) === "true" && (await page.locator("#bot-page .room-title").textContent()) === "pi");
  check("Chat tab explains the direct conversation before the first message", (await page.locator("#bot-page").textContent()).includes("outside every Project"));

  // Memory & Config is a tab of the Bot page, no longer a Side Peek.
  await page.locator("#bot-page .tab-btn[data-tab='config']").click();
  await page.waitForSelector("#bot-page button:has-text('Save config')");
  check("Bot Memory & Config lives in the Bot page", await page.locator("#side-peek").isHidden());
  await page.locator("#bot-page").getByRole("button", { name: "MEMORY.md" }).click();
  await page.locator("#bot-page").getByRole("button", { name: "Save file" }).click();
  await page.waitForSelector("#bot-page [role='status']:has-text('Saved MEMORY.md')");
  const del = page.locator("#bot-page").getByRole("button", { name: "Delete Bot" });
  check("Delete Bot uses two-step arming", (await del.count()) === 1);
  await del.click();
  check("Second delete step names the Bot it deletes", (await page.locator("#bot-page").getByRole("button", { name: "Confirm delete @pi" }).count()) === 1);

  // The Tasks tab keeps the cross-project task list and its zero-project bridge.
  await page.locator("#bot-page .tab-btn[data-tab='tasks']").click();
  check("Tasks tab invites creating a Project when there is none", (await page.locator("#bot-page").getByRole("button", { name: "Create Project Room" }).count()) === 1);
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
  const [taskId, botId] = await page.evaluate(() => [window.__STATE__.tasks[0].id, window.__STATE__.bots[0].id]);
  check("Room header shows #number and tags", (await page.locator("#room-view .room-number").textContent()) === "#2" && (await page.locator("#room-view .tag-pill").count()) === 2);
  check("Task + Comments renders record #1 once without duplication", (await page.locator("#room-view .comment-card").count()) === 1);
  check("Room files strip renders report.md and previewable chips", (await page.locator("#room-view .file-chip", { hasText: "report.md" }).count()) === 1);
  check("Task header carries a one-line current state", (await page.locator("#room-view .state-line").textContent()).includes("Stage: In progress"));

  // Only a recorded `delivered` is a delivery; the word PASS in text is not one.
  await mock("note", [taskId, botId, "PASS All tests passed"]);
  await page.waitForSelector("#room-view .comment-card[data-seq='2']");
  check("A Record that says PASS is not styled as a delivery", !(await page.locator("#room-view .comment-card[data-seq='2']").getAttribute("class")).includes("verdict"));

  // Inline title edit + tag add via + Tag.
  await page.locator("#room-view .editable-title").click();
  await page.locator("#room-view .title-edit-input").fill("Ship SQLite WAL");
  await page.locator("#room-view .title-edit-input").press("Enter");
  check("Inline title rename updates Room title", (await page.locator("#room-view .room-title").textContent()) === "Ship SQLite WAL");
  // A typed tag draft survives a poll-driven re-render of the editor.
  await page.locator("#room-view .tag-add-btn").click();
  await page.locator("#room-view .tag-input").fill("ur");
  await page.keyboard.press("Tab");
  await mock("note", [taskId, botId, "A Record lands while the tag draft is open"]);
  await page.waitForFunction(() => document.querySelector("#room-view")?.textContent.includes("A Record lands while the tag draft is open"));
  check("Typed tag draft survives a poll-driven re-render", (await page.locator("#room-view .tag-input").inputValue()) === "ur");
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

  // A paused terminal is its own Needs-you source, with the reported reason only.
  check("Blocked terminal is announced with what the terminal reported", (await page.locator("#room-view .status-banner").textContent()).includes("@pi is blocked") && (await page.locator("#room-view .status-banner").textContent()).includes("Trust folder?"));
  // The banner carries the blocked Bot's whole story, so its state-line entry stands down and returns when the panel clears.
  await page.waitForFunction(() => Boolean(document.querySelector("#room-view .status-banner")));
  const hiddenWhileBlocked = await page.evaluate(() => {
    const panels = [...document.querySelectorAll("#room-view .state-line .state-panel")].map((p) => p.textContent);
    const strip = document.querySelector("#room-view .live-activity-strip");
    return !panels.some((t) => t.includes("@pi")) && !panels.some((t) => t.includes("Needs you")) && (strip.hidden || !strip.textContent.includes("@pi"));
  });
  const workingPanel = { panel: "tr-demo", live: true, status: "working", reason: "", activity: "Patching store", directory: "/tmp/.tearoom/bots/pi-11112222", command: ["pi", "--model", "fast"], deliveryState: "submitted", deliverySeq: 1, deliveryError: "Blocked on trust prompt" };
  await mock("setPanel", [workingPanel]);
  // refreshStatuses runs on the poll cycle; nudge panel_info forward and wait out at most one natural poll.
  await page.evaluate(([room, bot]) => window.__TAURI_INTERNALS__.invoke("panel_info", { room, bot, includeContext: false }), [taskId, botId]);
  await page.waitForFunction(() => document.querySelector("#room-view .state-line")?.textContent.includes("@pi Working"), null, { timeout: 8000 });
  const backAfterClear = await page.evaluate(() => document.querySelector("#room-view .state-line").textContent.includes("@pi Working") && document.querySelectorAll("#room-view .status-banner").length === 0);
  const blockedPanel = { panel: "tr-demo", live: true, status: "blocked", reason: "permission", activity: "Trust folder?", directory: "/tmp/.tearoom/bots/pi-11112222", command: ["pi", "--model", "fast"], deliveryState: "unknown", deliverySeq: 1, deliveryError: "Blocked on trust prompt" };
  await mock("setPanel", [blockedPanel]);
  await page.evaluate(([room, bot]) => window.__TAURI_INTERNALS__.invoke("panel_info", { room, bot, includeContext: false }), [taskId, botId]);
  await page.waitForFunction(() => Boolean(document.querySelector("#room-view .status-banner")), null, { timeout: 8000 });
  check("A blocked Bot's banner replaces its state-line entry", hiddenWhileBlocked && backAfterClear);

  await page.locator("#room-view .roster-pill").first().click();
  await page.waitForSelector("#drawer:not([hidden])");
  check("Drawer surfaces Needs you guidance", (await page.locator("#drawer-feedback").textContent()).includes("Blocked on trust prompt"));
  await page.locator("#drawer-fullscreen").click();
  check("Terminal expands to full screen without detaching", (await page.locator("#app.drawer-full").count()) === 1 && (await page.locator("#drawer-fullscreen").textContent()) === "Split view" && (await page.locator("#drawer .xterm").count()) === 1);
  await page.locator("#drawer-fullscreen").click();
  check("Terminal returns to the split layout", (await page.locator("#app.drawer-full").count()) === 0);
  await page.locator("#drawer-restart").click();
  const restarted = await page.evaluate(() => window.__STATE__.calls.some((c) => c.cmd === "room_restart"));
  check("Drawer Fresh restart calls room_restart IPC", restarted);
  if (process.env.TEAROOM_SHOTS) {
    await page.waitForTimeout(200);
    await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-dark.png" });
    await page.emulateMedia({ colorScheme: "light" });
    await page.waitForTimeout(250);
    await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-light.png" });
    await page.emulateMedia({ colorScheme: "dark" });
    await page.waitForTimeout(200);
  }
  await page.locator("#drawer-close").click();

  // Duplicate as sibling task (optional title left blank).
  await page.locator("#room-view summary[aria-label='Room actions']").click();
  await page.getByRole("button", { name: "Duplicate as sibling task" }).click();
  await page.waitForSelector("#task-composer:not([hidden])");
  await page.locator("#task-composer input[name='task_title']").fill("");
  await page.getByRole("button", { name: "Save as To do" }).click();
  await page.waitForSelector("#room-view:not([hidden])");
  check("Blank title derives starter title from brief", (await page.locator("#room-view .room-title").textContent()).includes("Implement store"));
  const dupId = await page.evaluate(() => window.__STATE__.tasks[1].id);

  // Structured ask: numbered choices answer by reference and stay as a receipt.
  const askSeq = await mock("ask", [dupId, "Which scope?", ["Core only", "Core and CLI"]]);
  await page.waitForSelector("#room-view .ask-box .ask-option");
  check("Structured ask renders numbered choices", (await page.locator("#room-view .ask-option").allTextContents()).join("|") === "1  Core only|2  Core and CLI");
  check("Open ask raises Needs you in the task header", (await page.locator("#room-view .needs-you-badge").first().textContent()).includes("Needs your answer"));
  if (process.env.TEAROOM_SHOTS) await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-ask.png" });
  await page.locator("#room-view .ask-option").first().click();
  await page.waitForSelector("#room-view .ask-receipt");
  const sent = (await callsOf("send_message")).at(-1).args;
  check("Answering references the ask and wakes the asking Bot", sent.replyTo === `${dupId}#${askSeq}` && JSON.stringify(sent.to) === JSON.stringify([botId]), JSON.stringify(sent));
  check("Answered ask stays as a receipt", (await page.locator("#room-view .ask-receipt").textContent()).includes("Core only") && (await page.locator("#room-view .ask-option.chosen").count()) === 1);

  // An uncertain delivery is adjudicated per delivery; retry takes a second click.
  await mock("setUnknown", [dupId, [{ seq: 1, botId, error: "Blocked on trust prompt" }]]);
  await mock("block", [dupId, true]);
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Task row that needs the owner carries a reason line", (await page.locator("#project-view .row-needs-you").first().textContent()).includes("Blocked terminal") && (await page.locator("#project-view .row-needs-you").first().textContent()).includes("Uncertain delivery"));
  await page.locator("#project-view .hairline-row", { hasText: "Implement store" }).click();
  await page.waitForSelector("#side-peek:not([hidden]) .delivery-card");
  const peekChip = await page.locator("#side-peek .needs-you-badge").first().textContent();
  check("Two Needs-you reasons show at once on one task", peekChip.includes("Blocked terminal") && peekChip.includes("Uncertain delivery"), peekChip);
  const card = page.locator("#side-peek .delivery-card");
  check("Adjudication card scopes itself to one delivery", (await card.textContent()).includes("Delivery #1 to @pi") && (await card.textContent()).includes("does not deliver the task"));
  if (process.env.TEAROOM_SHOTS) await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-adjudicate.png" });
  check("Status pills stay on one line with the Side Peek open", await page.evaluate(() => {
    const pills = [...document.querySelectorAll("#project-view .filter-bar .filter-pill")];
    const tops = new Set(pills.map((p) => Math.round(p.getBoundingClientRect().top)));
    return pills.length >= 5 && tops.size === 1;
  }));
  await card.getByRole("button", { name: "Retry" }).click();
  check("Retry arms a second confirmation before anything is sent", (await card.getByRole("button", { name: "Confirm retry to @pi" }).count()) === 1 && (await callsOf("delivery_resolve")).length === 0);
  await card.getByRole("button", { name: "Confirm retry to @pi" }).click();
  await page.waitForFunction(() => window.__STATE__.calls.some((c) => c.cmd === "delivery_resolve"));
  const resolve = (await callsOf("delivery_resolve"))[0].args;
  check("Confirmed retry settles one delivery to one Bot", resolve.outcome === "retry" && resolve.confirm === true && resolve.seq === 1 && resolve.bot === botId && resolve.room === dupId, JSON.stringify(resolve));
  await page.waitForFunction(() => !document.querySelector("#side-peek .delivery-card"), null, { timeout: 8000 });
  check("Settling the delivery leaves a blocked terminal flagged", (await page.locator("#side-peek .needs-you-badge").first().textContent()).includes("Blocked terminal"));
  await page.keyboard.press("Escape");
  check("Escape closes the Side Peek", await page.locator("#side-peek").isHidden());

  // A second waiting note on a task that is already waiting must still rebuild the task lists.
  await page.evaluate(([room, bot]) => window.__TAURI_INTERNALS__.invoke("send_message", { room, text: "Waiting on review", to: [], author: bot, replyTo: null, progress: "waiting", idempotencyKey: null }), [dupId, botId]);
  await page.waitForFunction((id) => document.querySelector(`#project-view .hairline-row[data-task-id="${id}"] .row-context`)?.textContent === "Waiting on review", dupId);
  check("A new waiting note refreshes the project row on the next poll", (await page.locator(`#project-view .hairline-row[data-task-id="${dupId}"] .row-context`).textContent()) === "Waiting on review");

  // Cancel the duplicate; it moves to History.
  await page.locator("#project-view .hairline-row", { hasText: "Implement store" }).click();
  await page.waitForSelector("#side-peek:not([hidden])");
  await page.locator("#side-peek button[aria-label='Expand task']").click();
  await page.waitForSelector("#room-view:not([hidden])");
  // A blank waiting reason still records the stage: send_message needs a non-empty note.
  await page.locator("#room-view .status-trigger").click();
  await page.getByRole("button", { name: "◷ Mark waiting…" }).click();
  await page.getByRole("button", { name: "Mark waiting", exact: true }).click();
  const waitingSend = (await callsOf("send_message")).filter((c) => c.args.room === dupId && c.args.progress === "waiting").at(-1)?.args;
  check("Blank waiting reason records the stage with a default note", typeof waitingSend?.text === "string" && waitingSend.text.length > 0, JSON.stringify(waitingSend));
  await page.waitForFunction(() => !document.querySelector("#room-view .panel-box input.text-input"));
  await page.locator("#room-view .status-trigger").click();
  await page.getByRole("button", { name: "⊘ Cancel task…" }).click();
  // The typed cancel reason must survive a poll-driven re-render of the prompt.
  await page.locator("#room-view .panel-box input.text-input").fill("No longer needed; superseded by #2");
  await page.keyboard.press("Tab");
  await mock("note", [dupId, botId, "A Record lands while the cancel reason is being typed"]);
  await page.waitForFunction(() => document.querySelector("#room-view")?.textContent.includes("A Record lands while the cancel reason is being typed"));
  check("Typed cancel reason survives a poll-driven re-render", (await page.locator("#room-view .panel-box input.text-input").inputValue()) === "No longer needed; superseded by #2");
  await page.getByRole("button", { name: "Confirm cancel task" }).click();
  const cancelSend = (await callsOf("send_message")).filter((c) => c.args.room === dupId && c.args.progress === "canceled").at(-1)?.args;
  check("Confirmed cancel records the preserved reason", cancelSend?.text === "No longer needed; superseded by #2", JSON.stringify(cancelSend));
  await page.waitForFunction(() => document.querySelector("#rail-projects .rail-history summary")?.textContent.includes("History (1)"));
  check("Canceled task moves to collapsible History in rail", (await page.locator("#rail-projects .rail-history summary", { hasText: "History (1)" }).count()) === 1);

  // Project Thread folds adjacent child events of one task; each stage still links to its Record.
  await mock("childEvent", [dupId, "canceled", 2]);
  await mock("childEvent", [dupId, "reopened", 3]);
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  await page.locator("#project-view .head-tabs .tab-btn", { hasText: "Thread" }).click();
  await page.waitForSelector("#project-view .comment-card.child-event .event-step");
  const steps = await page.locator("#project-view .event-step").allTextContents();
  check("Adjacent child events of one task fold into one card", (await page.locator("#project-view .comment-card.child-event").count()) === 1 && steps.join(" → ") === "canceled → reopened", steps.join());
  check("A written child event never claims a Bot was woken", (await page.locator("#project-view .comment-card.child-event .wake-badge").count()) === 0);
  await page.locator("#project-view .event-step").last().click();
  await page.waitForSelector("#room-view:not([hidden]) .comment-card.flash");
  check("A folded stage opens the task on the Record behind it", (await page.locator("#side-peek").isHidden()) && (await page.locator("#room-view .room-number").textContent()) === "#3");
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  await page.locator("#project-view .head-tabs .tab-btn", { hasText: "Tasks" }).click();

  // A question from a Bot is summarised on its row and answered inside the task.
  await mock("ask", [taskId, "Proceed with live device test or stop at dry-run?", ["Live device test", "Dry-run only"]]);
  await page.locator("#rail-projects button[data-room-id]").first().click();
  await page.waitForSelector("#project-view .row-needs-you");
  check("Task row summarises the open question", (await page.locator("#project-view .row-needs-you").first().textContent()).includes("Needs your answer: Proceed with live device test or stop at dry-run?"));

  // Project filter bar by tag & keyword, Side Peek slide-over card, Expand (pins tab), and Esc layering.
  await page.locator("#project-view .filter-select").first().selectOption("urgent");
  check("Project tag filter narrows visible tasks", (await page.locator("#project-view .hairline-row").count()) === 1);
  await page.locator("#project-view .filter-search").fill("#2");
  check("Project search matches #number", (await page.locator("#project-view .hairline-row").count()) === 1);

  await page.locator("#project-view .hairline-row").first().click();
  await page.waitForSelector("#side-peek:not([hidden])");
  check("Clicking task row slides out Task Side Peek beside list", (await page.locator("#project-view").isVisible()) && (await page.locator("#side-peek .room-number").textContent()) === "#2");
  check("Peeked row keeps selected highlight", (await page.locator("#project-view .hairline-row.selected").count()) === 1);
  check("Open ask offers its choices inside the task", (await page.locator("#side-peek .ask-option").count()) === 2);
  await page.locator("#side-peek button[aria-label='Open Bot terminal']").click();
  await page.waitForSelector("#drawer:not([hidden])");
  check("Terminal splits beside the readable task peek", await page.evaluate(() => {
    const peek = document.querySelector("#side-peek").getBoundingClientRect();
    const drawer = document.querySelector("#drawer");
    return peek.width > 0 && peek.right <= drawer.getBoundingClientRect().left
      && getComputedStyle(document.querySelector(".workspace-stage")).opacity === "1";
  }));
  await page.keyboard.press("Escape");
  check("First Escape closes Layer-2 terminal while keeping Layer-1 Side Peek open", (await page.locator("#drawer").isHidden()) && (await page.locator("#side-peek").isVisible()));
  await page.locator("#side-peek button[aria-label='Expand task']").click();
  await page.waitForSelector("#room-view:not([hidden])");
  check("Expand button promotes Side Peek to full Task view and pins tab", (await page.locator("#side-peek").isHidden()));
  await page.locator("#room-view .parent-crumb").click();
  await page.waitForSelector("#project-view:not([hidden])");
  check("Pinned task tabs coexist with the project preview tab", (await page.locator("#open-tabs:not([hidden]) .open-tab[data-preview='true']").count()) === 1 && (await page.locator("#open-tabs:not([hidden]) .open-tab[data-preview='false']").count()) === 2);

  // Messaging a Bot from its page opens that Bot's direct Room, never a task.
  await page.locator("#rail-bots button[data-bot-id]").first().click();
  await page.waitForSelector("#bot-page:not([hidden])");
  // A Bot page keeps the tab it was left on, like a Project keeps Tasks or Thread.
  await page.locator("#bot-page .tab-btn[data-tab='chat']").click();
  await page.waitForSelector("#bot-page button.send");
  check("Chat composer addresses the Bot by default", (await page.locator("#bot-page button.send").getAttribute("aria-label")) === "Send to @pi");
  // One open task plus one closed task that still needs the owner: the badge counts both.
  check("Tasks badge counts tasks that are open or need the owner", (await page.locator("#bot-page .tab-btn[data-tab='tasks']").textContent()) === "Tasks (2)");
  const tasksBefore = await page.evaluate(() => window.__STATE__.tasks.length);
  await page.locator("#bot-page #text").fill("Run quick health check");
  await page.locator("#bot-page #text").press("Enter");
  await page.waitForSelector("#bot-page .comment-card");
  check("A direct message opens the Bot's direct Room instead of a task", (await callsOf("bot_direct_room")).length === 1 && (await page.evaluate(() => window.__STATE__.tasks.length)) === tasksBefore && (await page.locator("#bot-page").textContent()).includes("Run quick health check"));
  check("Direct Rooms stay out of Projects", await page.evaluate(() => window.__STATE__.projects.length === 1));
  await page.locator("#bot-page #text").fill("Thanks");
  await page.locator("#bot-page #text").press("Enter");
  await page.waitForFunction(() => document.querySelectorAll("#bot-page .comment-card").length === 2);
  check("Later messages reuse the same direct Room", (await callsOf("bot_direct_room")).length === 1);
  if (process.env.TEAROOM_SHOTS) await page.screenshot({ animations: "disabled", path: "/tmp/tearoom-chat.png" });

  // Reading a long direct chat must survive a background task change that re-renders the page.
  const piRoom = await page.evaluate(() => window.__STATE__.direct.get(window.__STATE__.bots[0].id)?.id);
  for (let i = 0; i < 24; i += 1) await mock("note", [piRoom, botId, `Progress line ${i + 1}: keeps the direct chat tall enough to scroll.`]);
  await page.waitForFunction(() => document.querySelectorAll("#bot-page .comment-card").length >= 26);
  await page.evaluate(() => { const el = document.querySelector("#bot-page .view-scroll"); el.scrollTop = el.scrollHeight; });
  const kept = await page.evaluate(() => document.querySelector("#bot-page .view-scroll").scrollTop);
  check("Long direct chat is scrolled away from the top", kept > 0, String(kept));
  await page.evaluate(() => document.activeElement?.blur());
  await mock("ask", [taskId, "Keep this chat open while background tasks change?", []]);
  // The strip text proves the poll-driven re-render happened; the offset proves it survived.
  await page.waitForFunction((prev) => document.querySelector("#bot-page .view-scroll")?.scrollTop === prev && document.querySelector("#bot-page .needs-you-strip")?.textContent.includes("Keep this chat open"), kept);
  check("Direct chat keeps its scroll across a poll-driven re-render", (await page.evaluate(() => document.querySelector("#bot-page .view-scroll")?.scrollTop)) === kept);

  const other = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("bot_create", { name: "Reviewer", command: ["pi"] }));
  await page.locator(`#rail-bots button[data-bot-id="${other.id}"]`).waitFor();
  await page.locator("#bot-page #text").fill("Private draft for Pi");
  await page.locator(`#rail-bots button[data-bot-id="${other.id}"]`).click();
  await page.waitForFunction(() => document.querySelector("#bot-page .room-title")?.textContent === "Reviewer");
  check("Changing Bots never carries a direct draft to the other conversation", await page.locator("#bot-page #text").inputValue() === "");
  await page.locator("#bot-page #text").fill("Review only this request");
  await page.locator("#bot-page #text").press("Enter");
  await page.waitForFunction(() => document.querySelector("#bot-page .comment-card")?.textContent.includes("Review only this request"));
  const lastSend = (await callsOf("send_message")).at(-1).args;
  const otherRoom = await page.evaluate((id) => window.__STATE__.direct.get(id)?.id, other.id);
  check("A second Bot receives its own direct message, in its own Room", lastSend.room === otherRoom && lastSend.to.join() === other.id);
  await page.locator("#rail-projects button[data-room-id]").first().click();
  await page.waitForSelector("#project-view:not([hidden])");

  await page.locator("#rail-bots .rail-bot-toggle").first().click();
  check("Bot rail toggle expands active tasks inline", (await page.locator("#rail-bots .rail-bot-tasks .rail-task").count()) >= 1);
  await page.locator("#rail-search").fill("#2");
  check("Global rail search filters matching tasks", (await page.locator("#rail-projects .rail-task").count()) === 1);
  await page.locator("#rail-search").fill("");

  // A panel that is not running is a normal state, named plainly, with the way back.
  await mock("setPanel", [{ panel: "tr-demo", live: false }]);
  await page.locator("#project-view .roster-pill").first().click();
  await page.waitForSelector("#drawer:not([hidden])");
  await page.waitForFunction(() => document.getElementById("drawer-feedback").textContent.includes("Not running"));
  const idle = await page.locator("#drawer-feedback").textContent();
  check("Idle panel reads Not running with the way to resume", idle.includes("Not running (normal between tasks)") && idle.includes("send a message to @pi") && !idle.includes("reclaim"), idle);

  // Leaving for a New task closes the terminal drawer together with its full-screen layout.
  await page.locator("#drawer-fullscreen").click();
  check("Full-screen terminal hides the rail behind it", await page.locator("#new-task-btn").isHidden());
  await page.keyboard.press("Meta+n");
  await page.waitForSelector("#task-composer:not([hidden])");
  check("Navigating to New task closes stale terminal drawer and its full-screen layout", await page.locator("#drawer").isHidden() && (await page.locator("#app.drawer-full").count()) === 0);
});

server.close();
if (failures.length) {
  console.error(`\nFailed ${failures.length} check(s):\n${failures.join("\n")}`);
  process.exit(1);
}
console.log("\nAll desktop browser checks passed.");
