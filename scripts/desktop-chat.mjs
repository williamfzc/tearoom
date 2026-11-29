// Checked-in browser acceptance checks for desktop chat creation and retries.

import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { browserOptions, loadChromium, startUiServer } from "./browser-support.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const UI = resolve(process.argv[2] || join(here, "..", "app", "ui"));
const ARTIFACTS = resolve(process.env.BROWSER_ARTIFACT_DIR || "target/browser-tests/desktop-chat");
const chromium = await loadChromium("desktop-chat");
const browserLaunch = browserOptions(chromium);
const { server, baseUrl } = await startUiServer(UI);
const failures = [];

function check(name, condition, detail = "") {
  assert.ok(condition, `${name}${detail ? ` — ${detail}` : ""}`);
  console.log(`PASS ${name}`);
}

async function scenario(name, body) {
  const browser = await chromium.launch({ ...browserLaunch, headless: true });
  const context = await browser.newContext({ viewport: { width: 1180, height: 760 }, colorScheme: "light" });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const errors = [];
  // Project-only scenarios exercise existing Rooms. Creation is task-catalog
  // only now; keep the project fixture useful for read/send regressions.
  const withCatalog = !["existing project send", "definite send rejection", "recent project chooser"].includes(name);
  const withHistory = name === "history navigation";
  await context.addInitScript(({ root, withRecent, withCatalog, withHistory }) => {
    const project = {
      root,
      name: "Browser project",
      rooms: withCatalog || withRecent ? [] : [{
        id: "existing-project-room", name: "Existing project Room", parent: "",
        roles: ["builder"], coordinator: null, last: null,
      }],
      roleOptions: [
        { name: "builder", description: "Build the agreed change" },
        { name: "reviewer", description: "Check the result" },
      ],
    };
    const projects = [project];
    const taskWorkspace = {
      root: `${root}/tasks`, name: "Tasks",
      rooms: withHistory ? [{
        id: "done-task", name: "Completed task", parent: "", roles: ["claude"],
        coordinator: null, progress: "delivered", directory: null,
        last: { text: "Follow-up filed", author: "Casey", at: "2026-11-28T00:00:05.000Z" },
        handoffSeq: 3, outcome: { text: "Accepted after browser checks", author: "Casey", seq: 4, at: "2026-11-28T00:00:04.000Z" },
      }] : [],
      roleOptions: [],
    };
    const repository = `${root}/repo`;
    const existingWorktree = `${root}/some-worktree`;
    // What the desktop reads back from each bound path: kind and branch.
    const checkouts = {
      [repository]: ["checkout", "main"],
      [existingWorktree]: ["worktree", "fix/existing"],
      [`${root}/new-worktree`]: ["worktree", "feature/onboarding"],
    };
    const recentProjects = withRecent ? ["Previous project", "Another project"].map((name) => ({ root: `${root}/${name}`, name })) : [];
    const records = new Map();
    const savedByKey = new Map();
    const data = {
      createCalls: [], sendCalls: [], attachCalls: [], openCalls: [], roleCalls: [], botCalls: [],
      updateBotCalls: [], inspectCalls: [], bindCalls: [], worktreeCalls: [], bootstrapCalls: 0,
      pickCalls: 0, rooms: project.rooms, taskRooms: taskWorkspace.rooms, records: [],
    };
    let sendPlan = [];
    const refreshRecords = () => { data.records = [...records.values()].flat(); };
    if (withHistory) {
      records.set("done-task", [
        { room: "done-task", seq: 1, at: "2026-11-28T00:00:01.000Z", author: "Casey", content: { text: "Initial task note", mentions: [] } },
        { room: "done-task", seq: 2, at: "2026-11-28T00:00:02.000Z", author: "claude", content: { text: "Implemented the change", mentions: [] } },
        { room: "done-task", seq: 3, at: "2026-11-28T00:00:03.000Z", author: "Casey", content: { text: "Please verify the result", mentions: ["claude"] } },
        { room: "done-task", seq: 4, at: "2026-11-28T00:00:04.000Z", author: "Casey", content: { text: "Accepted after browser checks", mentions: [], room_progress: "delivered" } },
        { room: "done-task", seq: 5, at: "2026-11-28T00:00:05.000Z", author: "Casey", content: { text: "Follow-up filed", mentions: [] } },
      ]);
      refreshRecords();
    }
    const panels = new Map();
    window.__desktopTest = {
      data, armSend: (steps) => { sendPlan = steps; }, panels, externalTask, missingTask, unavailableTask,
      // A record authored by a role, as the CLI would append it, for avatar
      // and reply-reference checks. `replyTo` is the referenced record's id.
      addRecord: (room, author, text, replyTo) => persist({ room, author, to: [], text, replyTo }),
    };
    const persist = (request) => {
      const key = JSON.stringify([request.room, request.author, request.idempotencyKey]);
      if (request.idempotencyKey && savedByKey.has(key)) return savedByKey.get(key);
      const history = records.get(request.room) || [];
      const record = {
        room: request.room,
        seq: history.length + 1,
        at: new Date().toISOString(),
        author: request.author,
        content: {
          text: request.text, mentions: request.to, room_progress: request.roomProgress,
          ...(request.replyTo ? { reply_to: request.replyTo } : {}),
        },
      };
      history.push(record);
      if (request.idempotencyKey) savedByKey.set(key, record);
      records.set(request.room, history);
      const room = [...project.rooms, ...taskWorkspace.rooms].find(({ id }) => id === request.room);
      if (room) {
        room.last = { text: request.text, author: request.author, at: record.at };
        if (request.roomProgress === "delivered") room.progress = "delivered";
        if (request.roomProgress === "reopened" || (request.to.length && room.progress === "todo")) room.progress = "in_progress";
      }
      refreshRecords();
      return record;
    };
    window.__TAURI__ = { core: { Channel: class {}, invoke: async (name, request = {}) => {
      if (name === "workspaces") return {
        actor: "Casey", workspaces: structuredClone(projects),
        recentProjects: recentProjects.filter(({ root }) => !projects.some((p) => p.root === root)),
        ...(withCatalog ? { taskWorkspace: structuredClone(taskWorkspace), recentRepositories: [{ root: repository, name: "Tearoom" }] } : {}),
      };
      if (name === "workspace_open") {
        data.openCalls.push(request.root);
        const selected = recentProjects.find(({ root }) => root === request.root);
        projects.push({ ...selected, rooms: [{ id: "saved-task", name: "Saved task", parent: "", progress: "todo", roles: [] }] });
        return { root: selected.root };
      }
      if (name === "workspace_pick") {
        data.pickCalls += 1;
        if (data.pickCalls === 1) return { root: null };
        const added = { root: `${root}/added`, name: "Second project", rooms: [], roleOptions: [] };
        projects.push(added);
        return { root: added.root };
      }
      if (name === "create_task") {
        data.createCalls.push(request);
        const room = {
          id: `task-${data.createCalls.length}`, name: request.title, parent: "", roles: [],
          coordinator: null, directory: null, created: new Date().toISOString(), last: null, progress: "todo",
        };
        taskWorkspace.rooms.push(room);
        if (request.note) persist({ room: room.id, author: request.author, to: [], text: request.note });
        return { room: structuredClone(room) };
      }
      if (name === "available_agents") return [
        { id: "claude", name: "Claude Code", configured: true, detectedModel: "codex/gpt-6.2-sol" },
        { id: "codex", name: "Codex", configured: true, detectedModel: "gpt-6.2-sol" },
      ];
      if (name === "bootstrap_agents") {
        data.bootstrapCalls += 1;
        if (withCatalog && data.bootstrapCalls === 1) {
          taskWorkspace.roleOptions.push(
            { name: "claude", agentType: "claude", description: "General-purpose tasks with Claude Code", configured: true, detectedModel: "codex/gpt-6.2-sol" },
            { name: "codex", agentType: "codex", description: "General-purpose tasks with Codex", configured: true, detectedModel: "gpt-6.2-sol" },
          );
        }
        return { created: withCatalog ? ["claude", "codex"] : [], agents: [] };
      }
      if (name === "save_project_role") {
        assertRoot(request.root);
        data.botCalls.push(request);
        const role = { name: request.name, agentType: request.agent, description: request.description || request.instructions, instructions: request.instructions, configured: true };
        if (request.model) role.model = request.model;
        taskWorkspace.roleOptions.push(role);
        return { name: taskWorkspace.name, role, roleOptions: structuredClone(taskWorkspace.roleOptions) };
      }
      if (name === "update_project_role") {
        assertRoot(request.root);
        data.updateBotCalls.push(request);
        const role = taskWorkspace.roleOptions.find((item) => item.name === request.name);
        role.instructions = request.instructions;
        role.description = request.description || request.instructions.split(/\r?\n/)[0] || "";
        if (request.model) role.model = request.model;
        else delete role.model;
        return { name: taskWorkspace.name, role: structuredClone(role), roleOptions: structuredClone(taskWorkspace.roleOptions) };
      }
      if (name === "update_room_roles") {
        assertRoot(request.root);
        data.roleCalls.push(request);
        const room = taskWorkspace.rooms.find(({ id }) => id === request.room);
        room.roles = [...room.roles.filter((role) => !request.remove.includes(role)), ...request.add];
        return { room: structuredClone(room) };
      }
      if (name === "task_pick_directory") return { directory: `${root}/notes` };
      if (name === "task_bind_directory") {
        data.bindCalls.push(request);
        const room = taskWorkspace.rooms.find(({ id }) => id === request.room);
        room.directory = request.directory || `${root}/tasks/work/${room.id}`;
        [room.directoryKind, room.directoryBranch] = request.directory ? (checkouts[room.directory] || ["folder", null]) : ["managed", null];
        return { directory: room.directory };
      }
      if (name === "task_worktrees") {
        data.inspectCalls.push(request.directory);
        if (request.directory !== repository) return null;
        return { primary: repository, current: repository, worktrees: [{ branch: "main", path: repository }, { branch: "fix/existing", path: existingWorktree }] };
      }
      if (name === "task_create_worktree") {
        data.worktreeCalls.push(request);
        const room = taskWorkspace.rooms.find(({ id }) => id === request.room);
        [room.directory, room.directoryKind, room.directoryBranch] = [`${root}/new-worktree`, "worktree", request.branch];
        return { directory: room.directory };
      }
      if (name === "room_records") {
        return { records: (records.get(request.room) || []).filter(({ seq }) => seq > request.after) };
      }
      if (name === "send_message") {
        data.sendCalls.push(request);
        const step = sendPlan.shift() || {};
        if (step.reject) throw new Error(step.reject);
        const record = persist(request);
        if (step.loseReply) throw new Error("Response lost after the record was saved.");
        return { record, warning: step.warning || null };
      }
      if (name === "panel_info") return panels.get(request.role) || { live: false };
      if (name === "attach_panel") {
        data.attachCalls.push(request.role);
        return { session: data.attachCalls.length };
      }
      if (name === "delete_room") {
        const count = (records.get(request.room) || []).length;
        if (!request.confirm) throw new Error(`deleting room '${request.room}' removes its ${count} record${count === 1 ? "" : "s"}; pass --confirm`);
        data.taskRooms = taskWorkspace.rooms = taskWorkspace.rooms.filter(({ id }) => id !== request.room);
        records.delete(request.room);
        refreshRecords();
        return { deleted: true };
      }
      if (["terminal_resize", "detach_panel"].includes(name)) return {};
      throw new Error(`Unexpected desktop command: ${name}`);
    } } };
    function assertRoot(value) {
      if (value !== taskWorkspace.root) throw new Error(`Expected task catalog, received ${value}`);
    }
    function externalTask() {
      const id = "cli-task";
      taskWorkspace.rooms.push({ id, name: "Triage support report", parent: "", roles: [], progress: "todo", directory: null });
      persist({ room: id, author: "Support intake", text: "Search clears after switching between Rooms.", to: [] });
    }
    // What the list shows when a bound directory has vanished underneath a task.
    function missingTask() {
      const id = "lost-task";
      taskWorkspace.rooms.push({
        id, name: "Lost checkout", parent: "", roles: [], progress: "todo",
        directory: `${root}/gone`, directoryMissing: true, directoryError: "task directory is unavailable",
      });
    }
    // What the chip shows when the binding cannot be read: the directory may
    // exist, so the label must not call it missing.
    function unavailableTask() {
      const id = "unbound-task";
      taskWorkspace.rooms.push({
        id, name: "Unreadable binding", parent: "", roles: [], progress: "todo",
        directory: `${root}/elsewhere`, directoryError: "task directory could not be read: permission denied",
      });
    }
  }, { root: `/tmp/tearoom-desktop-${name}`, withRecent: name === "recent project chooser", withCatalog, withHistory });

  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(String(error)));
  const state = () => page.evaluate(() => window.__desktopTest.data);
  const armSend = (steps) => page.evaluate((value) => window.__desktopTest.armSend(value), steps);
  const dialog = page.getByRole("dialog");
  const newChat = page.getByRole("button", { name: "New task", exact: true }).first();
  try {
    await page.goto(baseUrl);
    const surface = withCatalog ? ".task-face" : (name === "recent project chooser" ? "#gate" : ".desktop-face");
    await page.locator(surface).waitFor({ state: "visible", timeout: 5000 });
    await body({ page, dialog, newChat, state, armSend });
    check(`${name}: no page errors`, errors.length === 0, errors.join(" | "));
  } catch (error) {
    failures.push({ name, error: String(error?.stack || error) });
    await mkdir(ARTIFACTS, { recursive: true });
    const safeName = name.replace(/[^a-z0-9]+/gi, "-").toLowerCase();
    await page.screenshot({ path: join(ARTIFACTS, `${safeName}.png`), fullPage: true }).catch(() => {});
    await writeFile(join(ARTIFACTS, `${safeName}.json`), JSON.stringify({ error: String(error?.stack || error), errors, state: await state().catch(() => null) }, null, 2));
    console.error(`FAIL ${name}: ${String(error?.stack || error)}`);
  } finally {
    await context.close();
    await browser.close();
  }
}

console.log(`desktop-chat: ui=${UI} chrome=${browserLaunch.executablePath || "playwright default"}\n`);

await scenario("existing project send", async ({ page, state, armSend }) => {
  await page.getByRole("heading", { name: "Existing project Room" }).waitFor();
  await page.getByText("No messages yet.", { exact: true }).waitFor();
  const existing = await state();
  check("opening an existing project Room does not create a Room", existing.createCalls.length === 0 && existing.rooms.length === 1);

  const message = page.getByRole("textbox", { name: "Message" });
  await message.fill("First message from the desktop.");
  await page.getByRole("button", { name: /Send to @builder/ }).click();
  await page.getByText("First message from the desktop.", { exact: true }).waitFor();
  const firstSend = (await state()).sendCalls[0];
  check("the normal composer sends to the existing project's role", firstSend.text === "First message from the desktop." && firstSend.to.length === 1 && firstSend.to[0] === "builder" && firstSend.room === "existing-project-room");

  await armSend([{ warning: "wake unavailable" }]);
  await message.fill("Saved even though wake failed.");
  await page.getByRole("button", { name: /Send to @builder/ }).click();
  await page.getByRole("alert").filter({ hasText: "Message saved, but collaboration did not start" }).waitFor();
  const warned = await state();
  check(
    "saved-with-warning keeps the saved message visible and does not resubmit",
    warned.sendCalls.length === 2 && warned.records.some(({ content }) => content.text === "Saved even though wake failed.") &&
      (await message.inputValue()) === "",
  );
});

await scenario("definite send rejection", async ({ page, state, armSend }) => {
  await page.getByRole("heading", { name: "Existing project Room" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message" });
  await armSend([{ reject: "desktop send refused" }]);
  await message.fill("Retry this refused message.");
  await page.getByRole("button", { name: /Send to @builder/ }).click();
  await page.getByRole("alert").filter({ hasText: "desktop send refused" }).waitFor();
  const rejected = await state();
  check(
    "definite rejection keeps the draft and saves no record",
    rejected.sendCalls.length === 1 && rejected.records.length === 0 &&
      (await message.inputValue()) === "Retry this refused message.",
  );

  await armSend([{}]);
  await page.getByRole("button", { name: /Send to @builder/ }).click();
  await page.getByText("Retry this refused message.", { exact: true }).waitFor();
  const retried = await state();
  check(
    "manual retry sends once, saves one record, and clears the draft",
    retried.sendCalls.length === 2 && retried.records.length === 1 &&
      retried.records[0].content.text === "Retry this refused message." && (await message.inputValue()) === "",
  );
});

await scenario("task progress and role terminals", async ({ page, dialog, state, armSend }) => {
  const home = page.locator("#home-composer");
  const prompt = page.getByRole("textbox", { name: "Task prompt" });
  await prompt.fill("Fix Room search @cod");
  await page.getByRole("option", { name: /@codex/ }).click();
  await prompt.fill("Fix Room search @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  await home.getByRole("button", { name: "Assign to 2 roles" }).click();
  await page.locator("#rooms").getByText("In progress", { exact: true }).waitFor();
  await page.getByRole("heading", { name: "Fix Room search" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message" });
  await message.fill("Fix search and run the checks.");
  await page.getByRole("button", { name: "Save shared note" }).click();
  await page.locator("#rooms").getByText("In progress", { exact: true }).waitFor();

  await page.evaluate(() => {
    const mock = window.__desktopTest;
    mock.panels.set("claude", { live: true, status: "working", activity: "Running browser checks", directory: "/worktrees/tearoom/fix-room-search", branch: "fix/room-search" });
    mock.panels.set("codex", { live: true, status: "blocked", reason: "question" });
    mock.data.taskRooms[0].attentionRole = "codex";
  });
  await page.locator("#room-roles").getByText(/Running browser checks/).waitFor();
  await page.locator("#room-roles").getByText("Needs your reply", { exact: true }).waitFor();
  const avatar = page.getByRole("button", { name: /Open @claude.*terminal/ }).locator(".role-avatar");
  check("working Bot avatar pulses", await avatar.evaluate((node) => getComputedStyle(node).animationName) === "role-pulse");
  await page.emulateMedia({ reducedMotion: "reduce" });
  check("reduced motion keeps the working label and stops the pulse",
    await avatar.evaluate((node) => getComputedStyle(node).animationName) === "none" &&
    await page.locator("#room-roles").getByText(/Running browser checks/).isVisible());

  await page.evaluate(() => window.__desktopTest.addRecord("task-1", "claude", "Patched. Running browser checks."));
  await page.locator("#records").getByText("Patched. Running browser checks.", { exact: true }).waitFor({ timeout: 6000 });
  await page.evaluate(() => window.__desktopTest.addRecord(
    "task-1", "codex", "Confirming `search` works:\n```sh\nmake check-browser\n```", { room: "task-1", seq: 3 }));
  // The bubble's text also carries the reply reference, so match the message.
  await page.locator("#records .msg", { hasText: "Confirming" }).waitFor();
  check("inline and fenced code render cleanly",
    await page.locator("#records .inline-code").textContent() === "search" &&
    await page.locator("#records .msg-code code").textContent() === "make check-browser");
  const replyRef = page.locator("#records .reply-ref").filter({ hasText: "claude" }).first();
  check("a reply reference names the referenced record's author",
    await replyRef.textContent() === "↩ claude" &&
    (await replyRef.getAttribute("title")).includes("task-1#3"));
  await replyRef.click();
  check("clicking a reply reference highlights the target message",
    await page.locator('#records li[data-seq="3"]').evaluate((node) => node.classList.contains("flash")));
  await page.getByRole("button", { name: "Open @claude terminal", exact: true }).click();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("claude"));
  check("a role message's avatar opens that Bot's panel", await page.locator("#drawer").isVisible());
  await page.getByRole("button", { name: "Close panel view" }).click();

  await message.fill("Draft stays in the group.");
  await page.getByRole("button", { name: /Needs you: open @codex/ }).click();
  await page.locator("#drawer").waitFor();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("codex"));
  check("the drawer header carries the Bot's blocked state",
    await page.locator("#drawer-status").getAttribute("data-state") === "blocked");
  await page.locator('#drawer-roles button[data-role="claude"]').click();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("claude"));
  const contextLabels = await page.locator("#drawer-context .ctx-label").allTextContents();
  const contextValues = await page.locator("#drawer-context .ctx-value").allTextContents();
  check("the drawer labels the Agent's directory in label/value lines",
    contextLabels.join("|") === "Directory|Branch" &&
    contextValues.join("|") === "/worktrees/tearoom/fix-room-search|fix/room-search");
  await page.getByRole("button", { name: "Close panel view" }).click();
  check("role terminal switching preserves the group draft", (await message.inputValue()) === "Draft stays in the group.");

  await page.evaluate(() => window.__desktopTest.panels.set("codex", {
    live: true, status: "idle", deliveryState: "unknown", deliverySeq: 42, deliveryError: "The service stopped after submission",
  }));
  await page.locator("#room-roles").getByText(/Delivery uncertain/).waitFor();
  await page.getByRole("button", { name: /Needs you: open @codex/ }).click();
  const recovery = page.locator("#drawer-feedback");
  await recovery.filter({ hasText: /The service stopped after submission\. Inspect/ }).waitFor();
  await recovery.getByRole("button", { name: "Copy resolve commands" }).click();
  const resolveCmds = await page.evaluate(() => navigator.clipboard.readText());
  check("a live ready panel still explains the uncertain handoff and copies resolve commands",
    resolveCmds.includes("collab deliveries") && resolveCmds.includes("collab resolve --room") &&
      resolveCmds.includes("--seq 42 --role 'codex' --outcome retry --confirm") &&
      resolveCmds.includes("--seq 42 --role 'codex' --outcome skip") && await page.locator("#drawer-term").isVisible());
  await page.evaluate(() => window.__desktopTest.panels.set("codex", { live: true, status: "idle" }));
  await page.locator("#drawer-status").getByText("Ready", { exact: true }).waitFor();
  check("reconciliation clears the previous delivery guidance", await recovery.isHidden());
  await page.getByRole("button", { name: "Close panel view" }).click();

  await page.getByRole("button", { name: "Stage: In progress" }).click();
  await dialog.getByRole("heading", { name: "Mark delivered" }).waitFor();
  check("Mark delivered starts at the evidence field",
    await dialog.getByRole("textbox", { name: "Delivery evidence" }).evaluate((node) => document.activeElement === node));
  await dialog.getByRole("button", { name: "Cancel" }).click();
  check("clicking the header stage chip opens Mark delivered",
    await page.getByRole("button", { name: "Stage: In progress" }).isVisible());

  await page.getByRole("button", { name: "More Room actions" }).click();
  check("the header shows no message count", !(await page.locator("#stream-status").textContent()).includes("message"));
  check("both header actions stay reachable from the overflow menu",
    await page.getByRole("button", { name: "Mark delivered" }).isVisible() &&
    await page.getByRole("button", { name: "Delete this room and its history" }).isVisible());
  await page.keyboard.press("Escape");
  check("Escape closes the header menu", await page.locator(".room-actions details.overflow").evaluate((node) => !node.open));
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Mark delivered" }).click();
  await dialog.getByRole("textbox", { name: "Delivery evidence" }).fill("Browser checks passed. Commit abc123.");
  await armSend([{ loseReply: true }]);
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await dialog.getByRole("alert").filter({ hasText: "Response lost" }).waitFor();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await page.locator("#records .progress-tag.delivered").getByText("Delivered", { exact: true }).waitFor();
  await page.locator("#records").getByText("Browser checks passed. Commit abc123.", { exact: true }).waitFor();
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Reopen", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Reason" }).fill("Cover hidden subrooms too.");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await page.locator("#records .progress-tag.reopened").getByText("Reopened", { exact: true }).waitFor();
  const { sendCalls, records } = await state();
  const writes = sendCalls.slice(1);
  const progressWrites = writes.filter(({ roomProgress }) => roomProgress === "delivered");
  check("delivery and reopening write shared Room records without waking a Bot",
    writes.every(({ to }) => !to.length) && records.map(({ content }) => content.room_progress).filter(Boolean).join() === "delivered,reopened");
  check("a lost delivery response reuses the same CLI idempotency key",
    progressWrites.length === 2 && Boolean(progressWrites[0].idempotencyKey) && progressWrites[0].idempotencyKey === progressWrites[1].idempotencyKey);
});

await scenario("task groups retain collapsed subrooms", async ({ page }) => {
  const home = page.locator("#home-composer");
  await page.getByRole("textbox", { name: "Task prompt" }).fill("Parent task @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  await home.getByRole("button", { name: /Assign to / }).click();
  await page.getByRole("heading", { name: "Parent task" }).waitFor();
  await page.evaluate(() => {
    const [parent] = window.__desktopTest.data.taskRooms;
    window.__desktopTest.data.taskRooms.push({ ...parent, id: "child-task", parent: parent.id, name: "Child task" });
  });
  const child = page.locator("#rooms .room-item").filter({ hasText: "Child task" });
  await child.waitFor();
  await page.getByRole("button", { name: "Subrooms of Parent task" }).click();
  await child.waitFor({ state: "hidden" });
  const search = page.getByRole("searchbox", { name: "Search tasks" });
  await search.fill("Child task");
  await child.waitFor();
  await search.fill("");
  await child.waitFor({ state: "hidden" });
});

await scenario("explicit project picker", async ({ page, dialog, state }) => {
  const home = page.locator("#home-composer");
  await page.getByRole("textbox", { name: "Task prompt" }).fill("Current task @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  await home.getByRole("button", { name: /Assign to / }).click();
  await page.getByRole("heading", { name: "Current task" }).waitFor();
  const draft = page.getByRole("textbox", { name: "Message" });
  await draft.fill("Leave this draft here.");
  const openProject = page.locator("#add-project");
  const railMenu = page.getByRole("button", { name: "More rail actions" });
  await railMenu.click();
  await openProject.click();
  check("canceling the project picker leaves the current task open", (await state()).pickCalls === 1 && await draft.isVisible());
  await railMenu.click();
  await openProject.click();
  await page.locator("#rooms").getByText("Second project", { exact: true }).waitFor();
  check("explicitly opening a second project preserves the first task draft", await draft.inputValue() === "Leave this draft here.");
});

await scenario("recent project chooser", async ({ page, state }) => {
  const recent = page.getByRole("region", { name: "Recent projects" });
  await recent.getByRole("button", { name: "Previous project" }).waitFor();
  check("recent projects appear before the app opens them", (await state()).openCalls.length === 0);
  await recent.getByRole("button", { name: "Previous project" }).click();
  await page.getByRole("heading", { name: "Saved task" }).waitFor();
  check("selecting a recent project opens only that project", (await state()).openCalls.length === 1);
  await page.getByRole("button", { name: "More rail actions" }).click();
  await page.locator("#add-project").click();
  const picker = page.getByRole("dialog", { name: "Open project" });
  await picker.getByRole("button", { name: "Another project" }).waitFor();
  check("the sidebar picker keeps the other recent project available",
    await picker.getByRole("button", { name: "Previous project" }).count() === 0);
});

await scenario("history navigation", async ({ page }) => {
  const historyTab = page.getByRole("button", { name: "History", exact: true });
  await historyTab.waitFor();
  await historyTab.click();
  const task = page.locator('#rooms .room-item[data-evidence-seq="4"]');
  await task.waitFor();
  check("History shows delivered tasks with an evidence sequence", await task.getAttribute("data-evidence-seq") === "4");

  const search = page.getByRole("searchbox", { name: "Search tasks" });
  await search.fill("after browser checks");
  await task.waitFor();
  check("history search matches words in the delivery evidence", await task.isVisible());
  await task.click();
  await page.locator('#records li[data-seq="4"]').waitFor();
  check("opening a historical task focuses its evidence despite a newer message",
    await page.locator('#records li[data-seq="4"]').evaluate((node) => node === document.activeElement) &&
      await page.locator('#records li[data-seq="5"]').isVisible());
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Latest handoff" }).click();
  check("Latest handoff reaches the exact addressed record beneath newer notes",
    await page.locator('#records li[data-seq="3"]').evaluate((node) => node === document.activeElement));
  check("the copy control beside a focused handoff leaves the message readable",
    await page.locator('#records li[data-seq="3"]').evaluate((node) =>
      node.querySelector(".msg-copy").getBoundingClientRect().right <= node.querySelector(".bubble").getBoundingClientRect().left));
  const activeTab = page.getByRole("button", { name: "Active", exact: true });
  await activeTab.click();
  check("Active remains selectable with a delivered Room open", await activeTab.getAttribute("aria-pressed") === "true");

});

await scenario("bot setup from the rail", async ({ page, state }) => {
  await page.getByRole("button", { name: "Roles" }).click();
  const bots = page.locator("#bot-setup");
  await bots.getByRole("button", { name: "Edit claude" }).waitFor();
  await bots.getByRole("button", { name: "Edit claude" }).click();
  await bots.getByRole("textbox", { name: "Standing instructions" }).fill("Reply concisely in Chinese.");
  await bots.getByRole("textbox", { name: "Model override" }).fill("opus");
  await bots.getByRole("button", { name: "Save changes" }).click();
  await bots.getByText("claude updated.").waitFor();
  const updates = (await state()).updateBotCalls;
  check("editing a bootstrapped agent saves custom instructions and model override",
    updates.length === 1 && updates[0].name === "claude" && updates[0].instructions === "Reply concisely in Chinese." && updates[0].model === "opus");

  await bots.getByRole("button", { name: "New role", exact: true }).click();
  await bots.getByRole("textbox", { name: "Name", exact: true }).fill("reviewer");
  await bots.getByRole("textbox", { name: "Purpose (optional)" }).fill("Verify the result");
  await bots.getByRole("combobox", { name: "Run with" }).selectOption("codex");
  await bots.getByRole("textbox", { name: "Model override" }).fill("sonnet");
  await bots.getByRole("button", { name: "Create role" }).click();
  await bots.getByText("reviewer saved.").waitFor();
  await bots.getByRole("button", { name: "Edit reviewer" }).waitFor();
  const { botCalls } = await state();
  check("the Roles entry saves a reusable purpose and separate runtime and model",
    botCalls.length === 1 && botCalls[0].name === "reviewer" && botCalls[0].description === "Verify the result" &&
    botCalls[0].agent === "codex" && botCalls[0].model === "sonnet" &&
    botCalls[0].root.endsWith("/tasks"));
  await bots.getByRole("button", { name: "Done" }).click();
  check("the Bot editor closes without touching any Room", (await state()).createCalls.length === 0 && (await state()).taskRooms.length === 0);
});

await scenario("task-first desktop", async ({ page, dialog, newChat, state }) => {
  const home = page.locator("#home-composer");
  await home.waitFor({ state: "visible" });
  check("desktop startup auto-bootstraps ready agents and lands directly on the instant composer",
    (await state()).bootstrapCalls === 1 && (await state()).inspectCalls.length === 0 &&
    await page.getByRole("heading", { name: "New task" }).isVisible());
  check("the first run hides the task search until a task exists", await page.locator("#room-search").isHidden());
  const homePrompt = page.getByRole("textbox", { name: "Task prompt" });
  check("the new task starts unassigned and the action names that outcome",
    (await home.locator("#home-send").textContent()) === "Save as To do" &&
    await home.getByRole("button", { name: "Choose assignees" }).isVisible());

  await home.getByRole("button", { name: "Choose task directory" }).click();
  await dialog.getByRole("button", { name: "Tearoom", exact: true }).click();
  await dialog.getByRole("button", { name: /Primary checkout/ }).waitFor();
  await dialog.getByRole("button", { name: /Primary checkout/ }).click();
  check("draft directory choice updates the home composer chip before task creation",
    (await home.locator("#home-dir").textContent()).includes("Repo · main") &&
    (await state()).createCalls.length === 0);

  await homePrompt.fill("Review onboarding\nCheck the first-run screens.");
  const assignToggle = home.getByRole("button", { name: "Choose assignees" });
  await assignToggle.click();
  const codexSuggestion = page.getByRole("option", { name: /@codex/ });
  await codexSuggestion.waitFor();
  await assignToggle.click();
  await codexSuggestion.waitFor({ state: "hidden" });
  await assignToggle.click();
  await codexSuggestion.waitFor();
  check("clicking Assign again toggles the suggestion list and shows the saved Role's purpose",
    await codexSuggestion.getByText("General-purpose tasks with Codex").isVisible());
  await codexSuggestion.click();
  check("choosing an @ suggestion names the assignment on the action",
    (await home.locator("#home-send").textContent()) === "Assign to codex" &&
    (await homePrompt.inputValue()) === "Review onboarding\nCheck the first-run screens.");
  await homePrompt.fill("Review onboarding\nCheck the first-run screens. @cla");
  await page.keyboard.press("Enter");
  check("Enter picks the @ suggestion instead of submitting the draft",
    (await home.locator("#home-send").textContent()) === "Assign to 2 roles" &&
    await page.locator("#home-selection").getByRole("button", { name: "Remove @codex" }).isVisible() &&
    await page.locator("#home-selection").getByRole("button", { name: "Remove @claude" }).isVisible());
  await page.locator("#home-selection").getByRole("button", { name: "Remove @codex" }).click();
  check("clicking a New task assignee chip removes it in one click",
    (await home.locator("#home-send").textContent()) === "Assign to claude");
  await homePrompt.fill("Review onboarding\nCheck the first-run screens. @cod");
  await page.keyboard.press("Enter");
  await home.getByRole("button", { name: "Assign to 2 roles" }).click();
  await page.getByRole("heading", { name: "Review onboarding" }).waitFor();
  await page.locator("#records").getByText("Check the first-run screens.").waitFor();
  check("instant dispatch creates the task, binds directory, adds both agents, and sends in one step",
    (await state()).createCalls.length === 1 &&
    (await state()).bindCalls.length === 1 &&
    (await state()).roleCalls.length === 1 &&
    (await state()).sendCalls.length === 1 &&
    [...(await state()).sendCalls[0].to].sort().join(",") === "claude,codex" &&
    await page.getByRole("button", { name: "Repo · main", exact: true }).isVisible());
  check("the rail names and shows the task search once tasks exist",
    await page.getByRole("searchbox", { name: "Search tasks" }).isVisible());
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Copy room link" }).click();
  const link = await page.evaluate(() => navigator.clipboard.readText());
  check("copy room link yields the CLI join recipe for this Room",
    link.includes("TEAROOM_TASK_HOME=") && link.includes("--task-list room roles") &&
    link.includes(`read --room '${(await state()).taskRooms.at(-1).id}'`) && link.includes("--to '@<worker-role>'") &&
    link.split("\n").filter((line) => !line.startsWith("#")).every((line) => !/[<>]/.test(line)));
  await page.keyboard.press("Escape");

  const tasks = page.getByRole("region", { name: "Task list" });
  await tasks.getByRole("region", { name: "In progress" }).getByRole("button", { name: "Review onboarding" }).waitFor();

  await newChat.click();
  await home.waitFor({ state: "visible" });
  check("New task returns to the centered composer and remembers the @-selected roles",
    (await home.locator("#home-send").textContent()) === "Assign to 2 roles");

  await homePrompt.fill("Empty unstaffed task @cod");
  await page.getByRole("option", { name: /@codex/ }).click();
  await homePrompt.fill("Empty unstaffed task @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  check("deselecting through @ returns the action to Save as To do",
    (await home.locator("#home-send").textContent()) === "Save as To do" &&
    await page.locator("#home-selection").isHidden());
  await homePrompt.fill("Empty unstaffed task\nJust a shared note for later.");
  await home.locator("#home-send").click();
  await page.getByRole("heading", { name: "Empty unstaffed task" }).waitFor();
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Empty unstaffed task" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  check("unstaffed task composer offers role selection and defaults to a shared note",
    await page.getByRole("button", { name: "Choose recipients" }).isVisible() &&
      await page.getByRole("button", { name: "Save shared note" }).isVisible());

  const roleCallsBeforeInvite = (await state()).roleCalls.length;
  await message.fill("Assign this existing task to Claude.");
  await page.getByRole("button", { name: "Choose recipients" }).click();
  const suggestion = page.getByRole("option", { name: /@claude/ });
  await suggestion.waitFor();
  check("typing @ offers saved Roles outside the Room with their join cost",
    await suggestion.getByText("Joins on send").isVisible());
  await suggestion.click();
  check("choosing an @ suggestion addresses the draft without a roster step",
    await page.getByRole("button", { name: "Send to @claude" }).isVisible());
  assert.equal(await message.inputValue(), "Assign this existing task to Claude.");
  await page.getByRole("button", { name: "Send to @claude" }).click();
  await page.getByText("Assign this existing task to Claude.", { exact: true }).waitFor();
  const afterInvite = await state();
  check("composer invite adds the missing Role before one addressed send",
    afterInvite.roleCalls.length === roleCallsBeforeInvite + 1 &&
      afterInvite.roleCalls.at(-1).add.join(",") === "claude" &&
      afterInvite.sendCalls.length === 2 && afterInvite.sendCalls.at(-1).to.join(",") === "claude");

  await page.getByRole("button", { name: "Participants" }).click();
  const editor = page.getByRole("dialog", { name: "Participants" });
  check("Participants starts at the first role",
    await editor.getByRole("checkbox").first().evaluate((node) => document.activeElement === node));
  const roleCallsBeforeEditor = (await state()).roleCalls.length;
  await editor.getByRole("checkbox", { name: "codex" }).check();
  await editor.getByRole("button", { name: "Save participants" }).click();
  await page.getByRole("button", { name: /Open @claude.*terminal/ }).waitFor();
  check("adding a participant later changes only the roster, not wake count",
    (await state()).roleCalls.length === roleCallsBeforeEditor + 1 && (await state()).sendCalls.length === 2);

  await message.fill("Check the changes @cod");
  const currentRole = page.getByRole("option", { name: /@codex/ });
  check("the composer also shows a current participant's purpose",
    await currentRole.getByText("General-purpose tasks with Codex").isVisible());
  await currentRole.click();
  const recipient = page.getByRole("button", { name: "Remove @codex" });
  await recipient.focus();
  await page.evaluate(() => window.__desktopTest.panels.set("codex", { live: true, status: "working" }));
  await page.getByRole("button", { name: "Queue for @codex" }).waitFor();
  check("background status updates keep focus on the draft recipient", await recipient.evaluate((node) => node === document.activeElement));
  await recipient.press("Enter");
  await message.fill("");

  await page.getByRole("button", { name: "Repo · main" }).isVisible().catch(() => false);
  await page.getByRole("button", { name: "Bind directory" }).click();
  check("the directory picker starts at its first available choice",
    await dialog.getByRole("button", { name: "Choose directory…" }).evaluate((node) => document.activeElement === node));
  await dialog.getByRole("button", { name: "Tearoom", exact: true }).click();
  await dialog.getByRole("button", { name: /Worktree · fix\/existing/ }).click();
  await page.getByRole("button", { name: "Worktree · fix/existing", exact: true }).waitFor();
  check("the chip names a linked worktree by its branch", await page.getByRole("button", { name: "Worktree · fix/existing", exact: true }).isVisible());

  await page.evaluate(() => {
    window.__desktopTest.panels.set("claude",
      { live: true, status: "idle", directory: "/worktrees/tearoom/onboarding", branch: "fix/existing", model: "opus" });
  });
  await page.getByRole("button", { name: /Open @claude.*terminal/ }).click();
  await page.locator("#drawer-context .ctx-label").filter({ hasText: "Model" }).waitFor();
  check("the drawer names the Bot's model under its branch",
    (await page.locator("#drawer-context .ctx-label").allTextContents()).join("|") === "Directory|Branch|Model" &&
    (await page.locator("#drawer-context .ctx-value").allTextContents()).join("|") ===
      "/worktrees/tearoom/onboarding|fix/existing|opus");
  await page.getByRole("button", { name: "Close panel view" }).click();

  await page.evaluate(() => window.__desktopTest.externalTask());
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Triage support report" }).click();
  await page.locator("#records").getByText("Search clears after switching between Rooms.").waitFor();
  check("a task added outside the app appears with its existing note on the next refresh", (await state()).createCalls.length === 2);

  await page.evaluate(() => window.__desktopTest.missingTask());
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Lost checkout", exact: true }).waitFor();
  await tasks.getByRole("button", { name: "Needs you: locate the missing task directory in Lost checkout" }).click();
  await page.getByRole("button", { name: "Directory missing · Locate…", exact: true }).waitFor();
  check("an empty unstaffed task shows setup guidance",
    await page.locator("#records").getByText(/Use Add participants above/).isVisible());
  check("the Needs-you marker selects the task and focuses its directory control",
    await page.evaluate(() => document.activeElement?.id) === "room-directory");
  check("the missing directory reads in the attention amber",
    await page.getByRole("button", { name: "Directory missing · Locate…", exact: true }).evaluate((node) =>
      getComputedStyle(node).color) === "rgb(133, 85, 0)");
  await page.evaluate(() => window.__desktopTest.unavailableTask());
  await tasks.getByRole("button", { name: "Needs you: locate the unavailable task directory in Unreadable binding" }).click();
  check("an unreadable directory binding also offers repair from the task list",
    await page.getByRole("button", { name: "Directory unavailable · Locate…", exact: true })
      .evaluate((node) => node === document.activeElement));

  await newChat.click();
  await homePrompt.fill("Blank unstaffed follow-up");
  await home.locator("#home-send").click();
  await page.getByRole("heading", { name: "Blank unstaffed follow-up" }).waitFor();
  const todoNames = await tasks.getByRole("region", { name: "To do" }).locator(".row-name").allTextContents();
  check("newer tasks appear first within each progress group",
    todoNames[0] === "Blank unstaffed follow-up");
  check("light theme keeps the home prompt placeholder readable",
    await message.evaluate((node) => getComputedStyle(node, "::placeholder").color) === "rgb(109, 109, 116)");
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Delete this room and its history" }).click();
  const confirmDelete = page.getByRole("button", { name: "Confirm deleting this room and its history" });
  await confirmDelete.waitFor();
  check("first Delete click keeps the menu open with record count",
    await page.locator(".room-actions details.overflow").evaluate((node) => node.open) &&
    (await confirmDelete.textContent()) === "Confirm — 1 record");
  await confirmDelete.click();
  await page.getByRole("heading", { name: "New task" }).waitFor();
  check("confirming Delete removes the Room and leaves no dangling selection",
    !(await state()).taskRooms.some(({ name }) => name === "Blank unstaffed follow-up"));
  check("light theme error color keeps readable contrast",
    await page.locator("#home-error").evaluate((node) => getComputedStyle(node).color) === "rgb(198, 40, 40)");
});

await scenario("save a task without dispatching", async ({ page, state, newChat }) => {
  const home = page.locator("#home-composer");
  await page.getByRole("textbox", { name: "Task prompt" }).fill("Plan release review @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  check("the assignment action names the selected Role",
    (await home.locator("#home-send").textContent()) === "Assign to claude");
  await home.locator("#home-save").click();
  await page.getByRole("heading", { name: "Plan release review" }).waitFor();
  const data = await state();
  check("saving a To do does not start a selected Role",
    data.taskRooms[0].progress === "todo" && !data.sendCalls.length && !data.roleCalls.length);
  await newChat.click();
  check("saving a To do keeps the next task's remembered role preference",
    (await home.locator("#home-send").textContent()) === "Assign to claude");
});

await scenario("compact desktop navigation", async ({ page, newChat }) => {
  await page.setViewportSize({ width: 760, height: 570 });
  await newChat.click();
  const prompt = page.getByRole("textbox", { name: "Task prompt" });
  await prompt.fill("Check the narrow layout @");
  const menu = page.getByRole("listbox", { name: "Role suggestions" });
  await menu.waitFor();
  const card = await page.locator("#home-form").boundingBox();
  check("the compact new-task suggestion list fits below the form controls",
    (await menu.boundingBox()).y >= card.y + card.height);
  await prompt.press("Escape");
  await page.getByRole("button", { name: "Back to tasks" }).click();
  check("a compact desktop can return from a new task to the rail", await newChat.isVisible());
});

await scenario("retry first assignment", async ({ page, state, armSend }) => {
  await armSend([{ reject: "Initial assignment refused" }]);
  await page.getByRole("textbox", { name: "Task prompt" }).fill("Retry this task @cla");
  await page.getByRole("option", { name: /@claude/ }).click();
  await page.getByRole("button", { name: "Assign to claude" }).click();
  await page.getByRole("heading", { name: "Retry this task" }).waitFor();
  await page.getByRole("alert").filter({ hasText: "Initial assignment refused" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  assert.equal(await message.inputValue(), "Retry this task");

  await page.getByRole("button", { name: "Send to @claude" }).click();
  const saved = page.locator("#records").getByText("Retry this task", { exact: true });
  await saved.waitFor();
  const data = await state();
  check("retrying the first assignment reuses the saved task", data.createCalls.length === 1 &&
    data.sendCalls.length === 2 && data.sendCalls[0].room === data.sendCalls[1].room && data.records.length === 1);
});

await server.close();
if (failures.length) {
  console.error(`\n${failures.length} desktop scenario(s) failed; artifacts: ${ARTIFACTS}`);
  process.exit(1);
}
console.log("\nDesktop chat browser checks passed.");
