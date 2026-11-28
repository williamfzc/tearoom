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
  const errors = [];
  const withCatalog = name === "task-first desktop" || name === "bot setup from the rail";
  await context.addInitScript(({ root, withRecent, withCatalog }) => {
    const project = {
      root,
      name: "Browser project",
      rooms: [],
      roleOptions: [
        { name: "builder", description: "Build the agreed change" },
        { name: "reviewer", description: "Check the result" },
      ],
    };
    const projects = [project];
    const taskWorkspace = { root: `${root}/tasks`, name: "Tasks", rooms: [], roleOptions: [] };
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
      createCalls: [], sendCalls: [], attachCalls: [], openCalls: [], roleCalls: [], botCalls: [], inspectCalls: [], bindCalls: [], worktreeCalls: [],
      pickCalls: 0, rooms: project.rooms, taskRooms: taskWorkspace.rooms, records: [],
    };
    let sendPlan = [];
    const refreshRecords = () => { data.records = [...records.values()].flat(); };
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
      if (name === "create_chat") {
        data.createCalls.push(request);
        const room = {
          id: `chat-${data.createCalls.length}`,
          name: request.name || request.roles.join(" + "),
          parent: "",
          roles: [...request.roles],
          coordinator: null,
          last: null,
          progress: "todo",
        };
        project.rooms.push(room);
        records.set(room.id, []);
        refreshRecords();
        return { room: structuredClone(room), warning: null };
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
      if (name === "available_agents") return [{ id: "codex", name: "Codex" }];
      if (name === "save_project_role") {
        assertRoot(request.root);
        data.botCalls.push(request);
        const role = { name: request.name, agentType: request.agent, description: request.instructions };
        if (request.model) role.model = request.model;
        taskWorkspace.roleOptions.push(role);
        return { name: taskWorkspace.name, role, roleOptions: structuredClone(taskWorkspace.roleOptions) };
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
  }, { root: `/tmp/tearoom-desktop-${name}`, withRecent: name === "recent project chooser", withCatalog });

  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(String(error)));
  const state = () => page.evaluate(() => window.__desktopTest.data);
  const armSend = (steps) => page.evaluate((value) => window.__desktopTest.armSend(value), steps);
  const dialog = page.getByRole("dialog");
  const newChat = page.getByRole("button", { name: "New task", exact: true }).first();
  try {
    await page.goto(baseUrl);
    await page.locator(withCatalog ? ".task-face" : "#gate").waitFor({ state: "visible", timeout: 5000 });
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

await scenario("create and send", async ({ page, dialog, newChat, state, armSend }) => {
  await newChat.click();
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  check("cancel before confirmation creates no Room", (await state()).createCalls.length === 0 && (await state()).rooms.length === 0);

  await newChat.click();
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.getByRole("heading", { name: "builder" }).waitFor();
  await page.getByText("No messages yet.", { exact: true }).waitFor();
  const created = await state();
  check("confirm creates an empty Room", created.createCalls.length === 1 && created.rooms.length === 1 && created.records.length === 0);

  const message = page.getByRole("textbox", { name: "Message" });
  await message.fill("First message from the desktop.");
  await page.getByRole("button", { name: "Send message" }).click();
  await page.getByText("First message from the desktop.", { exact: true }).waitFor();
  const firstSend = (await state()).sendCalls[0];
  check("first send reaches the selected Bot", firstSend.text === "First message from the desktop." && firstSend.to.length === 1 && firstSend.to[0] === "builder");

  await armSend([{ warning: "wake unavailable" }]);
  await message.fill("Saved even though wake failed.");
  await page.getByRole("button", { name: "Send message" }).click();
  await page.getByRole("alert").filter({ hasText: "Message saved, but collaboration did not start" }).waitFor();
  const warned = await state();
  check(
    "saved-with-warning keeps the saved message visible and does not resubmit",
    warned.sendCalls.length === 2 && warned.records.some(({ content }) => content.text === "Saved even though wake failed.") &&
      (await message.inputValue()) === "",
  );
});

await scenario("definite send rejection", async ({ page, dialog, newChat, state, armSend }) => {
  await newChat.click();
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.getByRole("heading", { name: "builder" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message" });
  await armSend([{ reject: "desktop send refused" }]);
  await message.fill("Retry this refused message.");
  await page.getByRole("button", { name: "Send message" }).click();
  await page.getByRole("alert").filter({ hasText: "desktop send refused" }).waitFor();
  const rejected = await state();
  check(
    "definite rejection keeps the draft and saves no record",
    rejected.sendCalls.length === 1 && rejected.records.length === 0 &&
      (await message.inputValue()) === "Retry this refused message.",
  );

  await armSend([{}]);
  await page.getByRole("button", { name: "Send message" }).click();
  await page.getByText("Retry this refused message.", { exact: true }).waitFor();
  const retried = await state();
  check(
    "manual retry sends once, saves one record, and clears the draft",
    retried.sendCalls.length === 2 && retried.records.length === 1 &&
      retried.records[0].content.text === "Retry this refused message." && (await message.inputValue()) === "",
  );
});

await scenario("task progress and role terminals", async ({ page, dialog, newChat, state, armSend }) => {
  await newChat.click();
  await dialog.getByRole("textbox", { name: "Task name" }).fill("Fix Room search");
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("checkbox", { name: /reviewer/ }).check();
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.locator("#rooms").getByText("To do", { exact: true }).waitFor();
  await page.getByRole("heading", { name: "Fix Room search" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message" });
  await message.fill("Fix search and run the checks.");
  await page.getByRole("button", { name: "Send message" }).click();
  await page.locator("#rooms").getByText("In progress", { exact: true }).waitFor();

  await page.evaluate(() => {
    const mock = window.__desktopTest;
    mock.panels.set("builder", { live: true, status: "working", activity: "Running browser checks", directory: "/worktrees/tearoom/fix-room-search", branch: "fix/room-search" });
    mock.panels.set("reviewer", { live: true, status: "blocked", reason: "question" });
    mock.data.rooms[0].attentionRole = "reviewer";
  });
  await page.locator("#room-roles").getByText(/Running browser checks/).waitFor();
  await page.locator("#room-roles").getByText("Needs your reply", { exact: true }).waitFor();
  const avatar = page.getByRole("button", { name: /Open @builder.*terminal/ }).locator(".role-avatar");
  check("working Bot avatar pulses", await avatar.evaluate((node) => getComputedStyle(node).animationName) === "role-pulse");
  await page.emulateMedia({ reducedMotion: "reduce" });
  check("reduced motion keeps the working label and stops the pulse",
    await avatar.evaluate((node) => getComputedStyle(node).animationName) === "none" &&
    await page.locator("#room-roles").getByText(/Running browser checks/).isVisible());

  await page.evaluate(() => window.__desktopTest.addRecord("chat-1", "builder", "Patched. Running browser checks."));
  await page.locator("#records").getByText("Patched. Running browser checks.", { exact: true }).waitFor({ timeout: 6000 });
  await page.evaluate(() => window.__desktopTest.addRecord(
    "chat-1", "reviewer", "Confirming `search` works:\n```sh\nmake check-browser\n```", { room: "chat-1", seq: 2 }));
  // The bubble's text also carries the reply reference, so match the message.
  await page.locator("#records .msg", { hasText: "Confirming" }).waitFor();
  check("inline and fenced code render cleanly",
    await page.locator("#records .inline-code").textContent() === "search" &&
    await page.locator("#records .msg-code code").textContent() === "make check-browser");
  const replyRef = page.locator("#records .reply-ref").filter({ hasText: "builder" }).first();
  check("a reply reference names the referenced record's author",
    await replyRef.textContent() === "↩ builder" &&
    (await replyRef.getAttribute("title")).includes("chat-1#2"));
  await replyRef.click();
  check("clicking a reply reference highlights the target message",
    await page.locator('#records li[data-seq="2"]').evaluate((node) => node.classList.contains("flash")));
  await page.getByRole("button", { name: "Open @builder terminal", exact: true }).click();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("builder"));
  check("a role message's avatar opens that Bot's panel", await page.locator("#drawer").isVisible());
  await page.getByRole("button", { name: "Close panel view" }).click();

  await message.fill("Draft stays in the group.");
  await page.getByRole("button", { name: /Needs you: open @reviewer/ }).click();
  await page.locator("#drawer").waitFor();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("reviewer"));
  check("the drawer header carries the Bot's blocked state",
    await page.locator("#drawer-status").getAttribute("data-state") === "blocked");
  await page.locator('#drawer-roles button[data-role="builder"]').click();
  await page.waitForFunction(() => window.__desktopTest.data.attachCalls.includes("builder"));
  const contextLabels = await page.locator("#drawer-context .ctx-label").allTextContents();
  const contextValues = await page.locator("#drawer-context .ctx-value").allTextContents();
  check("the drawer labels the Agent's directory in label/value lines",
    contextLabels.join("|") === "Directory|Branch" &&
    contextValues.join("|") === "/worktrees/tearoom/fix-room-search|fix/room-search");
  await page.getByRole("button", { name: "Close panel view" }).click();
  check("role terminal switching preserves the group draft", (await message.inputValue()) === "Draft stays in the group.");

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
  await page.locator("#rooms").getByText("Delivered", { exact: true }).waitFor();
  await page.locator("#records .progress-tag.delivered").getByText("Delivered", { exact: true }).waitFor();
  await page.locator("#records").getByText("Browser checks passed. Commit abc123.", { exact: true }).waitFor();
  await page.getByRole("button", { name: "More Room actions" }).click();
  await page.getByRole("button", { name: "Reopen", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Reason" }).fill("Cover hidden subrooms too.");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await page.locator("#rooms").getByText("In progress", { exact: true }).waitFor();
  await page.locator("#records .progress-tag.reopened").getByText("Reopened", { exact: true }).waitFor();
  const { sendCalls, records } = await state();
  const writes = sendCalls.slice(1);
  check("delivery and reopening write shared Room records without waking a Bot",
    writes.every(({ to }) => !to.length) && records.map(({ content }) => content.room_progress).filter(Boolean).join() === "delivered,reopened");
  check("a lost delivery response reuses the same CLI idempotency key",
    Boolean(writes[0].idempotencyKey) && writes[0].idempotencyKey === writes[1].idempotencyKey);
});

await scenario("task groups retain collapsed subrooms", async ({ page, dialog, newChat }) => {
  await newChat.click();
  await dialog.getByRole("textbox", { name: "Task name" }).fill("Parent task");
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.getByRole("heading", { name: "Parent task" }).waitFor();
  await page.evaluate(() => {
    const [parent] = window.__desktopTest.data.rooms;
    window.__desktopTest.data.rooms.push({ ...parent, id: "child-task", parent: parent.id, name: "Child task" });
  });
  const child = page.locator("#rooms .room-item").filter({ hasText: "Child task" });
  await child.waitFor();
  await page.getByRole("button", { name: "Subrooms of Parent task" }).click();
  await child.waitFor({ state: "hidden" });
  const search = page.getByRole("searchbox", { name: "Search rooms" });
  await search.fill("Child task");
  await child.waitFor();
  await search.fill("");
  await child.waitFor({ state: "hidden" });
});

await scenario("explicit project picker", async ({ page, dialog, newChat, state }) => {
  await newChat.click();
  await dialog.getByRole("textbox", { name: "Task name" }).fill("Current task");
  await dialog.getByRole("checkbox", { name: /builder/ }).check();
  await dialog.getByRole("button", { name: "Create task" }).click();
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

await scenario("bot setup from the rail", async ({ page, state }) => {
  await page.getByRole("button", { name: "More rail actions" }).click();
  await page.getByRole("button", { name: "Bots", exact: true }).click();
  const bots = page.getByRole("dialog", { name: "Bots" });
  await bots.getByRole("textbox", { name: "Name", exact: true }).fill("reviewer");
  await bots.getByRole("combobox", { name: "Tool" }).selectOption("codex");
  await bots.getByRole("textbox", { name: "Model" }).fill("sonnet");
  await bots.getByRole("button", { name: "Save Bot" }).click();
  await bots.getByText("reviewer saved.").waitFor();
  await bots.locator(".chat-role-model", { hasText: "sonnet" }).waitFor();
  const { botCalls } = await state();
  check("the rail's Bots entry creates a reusable Bot and round-trips its model",
    botCalls.length === 1 && botCalls[0].name === "reviewer" && botCalls[0].model === "sonnet" &&
    botCalls[0].root.endsWith("/tasks"));
  await bots.getByRole("button", { name: "Done" }).click();
  check("the Bot editor closes without touching any Room", (await state()).createCalls.length === 0 && (await state()).taskRooms.length === 0);
});

await scenario("task-first desktop", async ({ page, dialog, newChat, state }) => {
  check("empty catalog opens the task list without a project or directory probe", await page.getByText("Create your first task").isVisible() && (await state()).inspectCalls.length === 0);
  check("the first run hides the task search until a task exists", await page.locator("#room-search").isHidden());
  check("the empty task list offers Open project", await page.getByRole("button", { name: "Open project…" }).isVisible());
  await page.getByRole("button", { name: "Open project…" }).click();
  check("the empty list's Open project drives the same picker", (await state()).pickCalls === 1);
  await newChat.click();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  check("canceling New task creates no Room", (await state()).createCalls.length === 0 && (await state()).taskRooms.length === 0);
  await newChat.click();
  await dialog.getByRole("textbox", { name: "Task name" }).fill("Review onboarding");
  await dialog.getByRole("textbox", { name: "First note" }).fill("Check the first-run screens.");
  check("catalog intake shows a title and a note without project or Bot selection", !await dialog.getByRole("combobox", { name: "Project" }).isVisible() && await dialog.getByRole("checkbox").count() === 0);
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.getByRole("heading", { name: "Review onboarding" }).waitFor();
  await page.locator("#records").getByText("Check the first-run screens.").waitFor();
  check("the rail names and shows the task search once tasks exist",
    await page.getByRole("searchbox", { name: "Search tasks" }).isVisible());
  const tasks = page.getByRole("region", { name: "Task list" });
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Review onboarding" }).waitFor();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  check("unstaffed task composer asks for a shared note",
    (await message.getAttribute("placeholder")) === "Add a shared note · add participants to assign work");
  await message.fill("Share this with the group before assigning anyone.");
  await page.getByRole("button", { name: "Send message" }).click();
  await page.locator("#records").getByText("Share this with the group before assigning anyone.").waitFor();
  check("an unstaffed task sends an unaddressed note", (await state()).sendCalls[0].to.length === 0);

  await page.getByRole("button", { name: "Add participants" }).click();
  const editor = page.getByRole("dialog", { name: "Participants" });
  check("the unstaffed task's editor offers Bot setup without any checkbox",
    await editor.getByRole("button", { name: "Set up Bots" }).isVisible() && await editor.getByRole("checkbox").count() === 0);
  const bots = page.getByRole("dialog", { name: "Bots" });
  await page.getByRole("button", { name: "Set up Bots" }).click();
  check("the Bot editor is a separate dialog above the participant editor",
    await bots.evaluate((node) => node.tagName === "DIALOG" && node.open && node.querySelector("#bot-setup-form") !== null) &&
    await editor.getByRole("button", { name: "Cancel" }).isVisible());
  await bots.getByRole("textbox", { name: "Name", exact: true }).fill("builder");
  await bots.getByRole("combobox", { name: "Tool" }).selectOption("codex");
  await bots.getByRole("textbox", { name: "Model" }).fill("gpt-5.1-codex");
  await bots.getByRole("button", { name: "Save Bot" }).click();
  await bots.getByText("builder saved.").waitFor();
  check("the Bot editor shows the saved Bot's tool",
    (await bots.locator(".chat-role-agent").textContent()) === "codex");
  await bots.getByRole("button", { name: "Done" }).click();
  await editor.getByRole("checkbox", { name: "builder" }).waitFor();
  check("the participant editor shows the Bot's tool",
    (await editor.locator(".chat-role-agent").textContent()) === "codex");
  await editor.getByRole("checkbox", { name: "builder" }).check();
  await page.getByRole("button", { name: "Set up Bots" }).click();
  await bots.locator("#bot-setup-new summary").click();
  await bots.getByRole("textbox", { name: "Name", exact: true }).fill("reviewer");
  await bots.getByRole("combobox", { name: "Tool" }).selectOption("codex");
  await bots.getByRole("button", { name: "Save Bot" }).click();
  await bots.getByText("reviewer saved.").waitFor();
  await bots.getByRole("button", { name: "Done" }).click();
  await editor.getByRole("checkbox", { name: "reviewer" }).waitFor();
  check("returning from the Bot editor keeps the editor state and offers the new Bot",
    await editor.getByRole("checkbox", { name: "builder" }).isChecked() &&
    await editor.getByRole("checkbox", { name: "reviewer" }).isVisible());
  check("a Bot with a model shows it after its name in the participant editor",
    (await editor.locator(".chat-role-model").count()) === 1 &&
    (await editor.locator(".chat-role-model").textContent()) === "gpt-5.1-codex");
  const botSaves = (await state()).botCalls;
  check("the model round-trips into the save request only when set",
    botSaves[0].model === "gpt-5.1-codex" && !("model" in botSaves[1]));
  await dialog.getByRole("checkbox", { name: "builder" }).check();
  await dialog.getByRole("button", { name: "Save participants" }).click();
  await page.getByRole("button", { name: /Open @builder.*terminal/ }).waitFor();
  check("inviting a saved Bot updates the existing Room without addressing it", (await state()).roleCalls.length === 1 && (await state()).sendCalls.length === 1);

  await page.getByRole("button", { name: "Bind directory" }).click();
  await dialog.getByRole("button", { name: "Tearoom", exact: true }).click();
  await dialog.getByRole("button", { name: /Primary checkout/ }).waitFor();
  await dialog.getByRole("button", { name: /Primary checkout/ }).click();
  await page.getByRole("button", { name: "Repo · main", exact: true }).waitFor();
  check("the chip names a primary checkout by its branch", await page.getByRole("button", { name: "Repo · main", exact: true }).isVisible());
  await page.getByRole("button", { name: "Repo · main", exact: true }).click();
  await dialog.getByRole("button", { name: "Tearoom", exact: true }).click();
  await dialog.getByRole("button", { name: /Worktree · fix\/existing/ }).waitFor();
  await dialog.getByRole("button", { name: /Worktree · fix\/existing/ }).click();
  await page.getByRole("button", { name: "Worktree · fix/existing", exact: true }).waitFor();
  check("the chip names a linked worktree by its branch", await page.getByRole("button", { name: "Worktree · fix/existing", exact: true }).isVisible());
  await page.getByRole("button", { name: "Worktree · fix/existing", exact: true }).click();
  await dialog.getByRole("button", { name: "Tearoom", exact: true }).click();
  await dialog.getByRole("textbox", { name: "New worktree branch" }).fill("feature/onboarding");
  await dialog.getByRole("button", { name: "Create worktree" }).click();
  await page.getByRole("button", { name: "Worktree · feature/onboarding", exact: true }).click();
  await dialog.getByRole("button", { name: "Choose directory…", exact: true }).click();
  await page.getByRole("button", { name: "notes", exact: true }).click();
  await dialog.getByRole("button", { name: /Use task directory/ }).click();
  await page.getByRole("button", { name: "Task directory", exact: true }).waitFor();
  check("the managed task directory reads as Task directory", await page.getByRole("button", { name: "Task directory", exact: true }).isVisible());
  const bound = await state();
  check("only explicit directory selections inspect Git and bind within the same Room", bound.inspectCalls.length === 4 && bound.bindCalls.every(({ room }) => room === "task-1") && bound.worktreeCalls[0].branch === "feature/onboarding");

  await page.evaluate(() => {
    window.__desktopTest.panels.set("builder",
      { live: false, deliveryState: "pending", launchError: null });
  });
  await page.locator("#room-roles").getByText("Starting…", { exact: true }).waitFor();
  await page.getByRole("button", { name: /Open @builder.*terminal/ }).click();
  await page.locator("#drawer-feedback").getByText("Starting terminal for the queued assignment…").waitFor();
  await page.getByRole("button", { name: "Close panel view" }).click();

  await page.evaluate(() => {
    window.__desktopTest.panels.set("builder",
      { live: true, status: "unreported", deliveryState: "pending" });
  });
  await page.locator("#room-roles").getByText("Waiting for ready", { exact: true }).waitFor();
  check("an unreported live panel with a queued delivery does not pulse as working",
    await page.getByRole("button", { name: /Open @builder.*terminal/ }).locator(".role-avatar")
      .evaluate((node) => getComputedStyle(node).animationName) === "none");

  await page.evaluate(() => {
    window.__desktopTest.panels.set("builder",
      { live: false, deliveryState: "unknown", launchError: "hc did not confirm that the task started" });
  });
  await page.locator("#room-roles").getByText("Needs you", { exact: true }).waitFor();

  await page.evaluate(() => {
    window.__desktopTest.panels.set("builder",
      { live: true, status: "idle", directory: "/worktrees/tearoom/onboarding", branch: "feature/onboarding", model: "gpt-5.1-codex" });
  });
  await page.getByRole("button", { name: /Open @builder.*terminal/ }).click();
  await page.locator("#drawer-context .ctx-label").filter({ hasText: "Model" }).waitFor();
  check("the drawer names the Bot's model under its branch",
    (await page.locator("#drawer-context .ctx-label").allTextContents()).join("|") === "Directory|Branch|Model" &&
    (await page.locator("#drawer-context .ctx-value").allTextContents()).join("|") ===
      "/worktrees/tearoom/onboarding|feature/onboarding|gpt-5.1-codex");
  await page.getByRole("button", { name: "Close panel view" }).click();

  await message.fill("Please run the onboarding checks.");
  await page.getByRole("button", { name: "Send message" }).click();
  await tasks.getByRole("region", { name: "In progress" }).getByRole("button", { name: "Review onboarding" }).waitFor();
  check("the first addressed assignment moves the same task to In progress", (await state()).sendCalls[1].to.join() === "builder");
  await page.evaluate(() => window.__desktopTest.externalTask());
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Triage support report" }).click();
  await page.locator("#records").getByText("Search clears after switching between Rooms.").waitFor();
  check("a task added outside the app appears with its existing note on the next refresh", (await state()).createCalls.length === 1 && (await state()).sendCalls.length === 2);

  await page.evaluate(() => window.__desktopTest.missingTask());
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Lost checkout", exact: true }).waitFor();
  await tasks.getByRole("button", { name: "Needs you: locate the missing task directory in Lost checkout" }).click();
  await page.getByRole("button", { name: "Directory missing · Locate…", exact: true }).waitFor();
  check("the Needs-you marker selects the task and focuses its directory control",
    await page.evaluate(() => document.activeElement?.id) === "room-directory");
  check("the missing directory reads in the attention amber",
    await page.getByRole("button", { name: "Directory missing · Locate…", exact: true }).evaluate((node) =>
      getComputedStyle(node).color) === "rgb(245, 184, 46)");
  await page.getByRole("button", { name: "Directory missing · Locate…", exact: true }).click();
  await dialog.getByText("The task directory is missing; choose a directory or use the task directory to repair it.").waitFor();
  check("the bind dialog names the repair and hides Open directory for a missing directory",
    await dialog.getByRole("button", { name: "Open directory" }).count() === 0);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page.evaluate(() => window.__desktopTest.unavailableTask());
  await tasks.getByRole("region", { name: "To do" }).getByRole("button", { name: "Unreadable binding", exact: true }).click();
  const unavailable = page.getByRole("button", { name: "Directory unavailable · Locate…", exact: true });
  await unavailable.waitFor();
  check("a binding read failure reads as Directory unavailable with the error as its tooltip",
    await unavailable.evaluate((node) => getComputedStyle(node).color) === "rgb(245, 184, 46)" &&
    (await unavailable.getAttribute("title")).includes("could not be read"));
  check("light theme keeps the composer placeholder readable",
    await message.evaluate((node) => getComputedStyle(node, "::placeholder").color) === "rgb(109, 109, 116)");

  await newChat.click();
  await dialog.getByRole("textbox", { name: "Task name" }).fill("Empty unstaffed task");
  await dialog.getByRole("button", { name: "Create task" }).click();
  await page.getByRole("heading", { name: "Empty unstaffed task" }).waitFor();
  await page.locator("#records .empty-sub").waitFor();
  check("an empty unstaffed task explains how to start",
    (await page.locator("#records .empty-sub").textContent()).includes("Add participants above"));
  const todoNames = await tasks.getByRole("region", { name: "To do" }).locator(".row-name").allTextContents();
  check("newer tasks appear first within each progress group",
    todoNames[0] === "Empty unstaffed task");
});

await server.close();
if (failures.length) {
  console.error(`\n${failures.length} desktop scenario(s) failed; artifacts: ${ARTIFACTS}`);
  process.exit(1);
}
console.log("\nDesktop chat browser checks passed.");
