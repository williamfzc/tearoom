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
  await context.addInitScript(({ root }) => {
    const project = {
      root,
      name: "Browser project",
      rooms: [],
      roleOptions: [
        { name: "builder", description: "Build the agreed change" },
        { name: "reviewer", description: "Check the result" },
      ],
    };
    const records = new Map();
    const data = { createCalls: [], sendCalls: [], rooms: project.rooms, records: [] };
    let sendPlan = [];
    const refreshRecords = () => { data.records = [...records.values()].flat(); };
    window.__desktopTest = { data, armSend: (steps) => { sendPlan = steps; } };
    const persist = (request) => {
      const history = records.get(request.room) || [];
      const record = {
        room: request.room,
        seq: history.length + 1,
        at: new Date().toISOString(),
        author: request.author,
        content: { text: request.text, mentions: request.to },
      };
      history.push(record);
      records.set(request.room, history);
      const room = project.rooms.find(({ id }) => id === request.room);
      if (room) room.last = { text: request.text, author: request.author, at: record.at };
      refreshRecords();
      return record;
    };
    window.__TAURI__ = { core: { invoke: async (name, request = {}) => {
      if (name === "workspaces") return { actor: "Casey", workspaces: [project] };
      if (name === "create_chat") {
        data.createCalls.push(request);
        const room = {
          id: `chat-${data.createCalls.length}`,
          name: request.roles.join(" + "),
          parent: "",
          roles: [...request.roles],
          coordinator: null,
          last: null,
        };
        project.rooms.push(room);
        records.set(room.id, []);
        refreshRecords();
        return { room, warning: null };
      }
      if (name === "room_records") {
        return { records: (records.get(request.room) || []).filter(({ seq }) => seq > request.after) };
      }
      if (name === "send_message") {
        data.sendCalls.push(request);
        const step = sendPlan.shift() || {};
        if (step.reject) throw new Error(step.reject);
        const record = persist(request);
        return { record, warning: step.warning || null };
      }
      if (name === "panel_info") return { status: "missing" };
      throw new Error(`Unexpected desktop command: ${name}`);
    } } };
  }, { root: `/tmp/tearoom-desktop-${name}` });

  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(String(error)));
  const state = () => page.evaluate(() => window.__desktopTest.data);
  const armSend = (steps) => page.evaluate((value) => window.__desktopTest.armSend(value), steps);
  const dialog = page.getByRole("dialog");
  const newChat = page.getByRole("button", { name: "New chat", exact: true }).first();
  try {
    await page.goto(baseUrl);
    await page.locator("#gate").waitFor({ state: "visible", timeout: 5000 });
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
  await dialog.getByRole("button", { name: "Start chat" }).click();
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
  await dialog.getByRole("button", { name: "Start chat" }).click();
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

await server.close();
if (failures.length) {
  console.error(`\n${failures.length} desktop scenario(s) failed; artifacts: ${ARTIFACTS}`);
  process.exit(1);
}
console.log("\nDesktop chat browser checks passed.");
