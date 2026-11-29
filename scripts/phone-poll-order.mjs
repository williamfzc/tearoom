// Manual regression checks for phone polling and sending. Serves production
// app/ui with controlled HTTP responses via Playwright (`make phone-poll`).

import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { browserOptions, loadChromium, startUiServer } from "./browser-support.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const uiArg = process.argv[2];
const UI = resolve(uiArg || join(here, "..", "app", "ui"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const chromium = await loadChromium("phone-poll");
const browserLaunch = browserOptions(chromium);
const { server, baseUrl: BASE } = await startUiServer(UI);

const rooms = [{ id: "main", name: "Main", parent: "", description: "", created: "2026-01-01T00:00:00Z", roles: ["worker"], last: null }];
const results = [];
const fail = (name, detail = "") => results.push({ ok: false, name, detail });
const pass = (name, detail = "") => results.push({ ok: true, name, detail });
const check = (name, ok, detail = "") => {
  (ok ? pass : fail)(name, detail);
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` — ${detail}` : ""}`);
};

// Each scenario gets a fresh page so its call plan and interval are isolated.
async function scenario(name, { keepInterval, savedAuthor, hangSend = false, hangRecords = false }, body) {
  const browser = await chromium.launch({ ...browserLaunch, headless: true });
  const context = await browser.newContext({
    userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
    viewport: { width: 390, height: 844 },
    hasTouch: true,
  });
  await context.addInitScript(({ base, keep, author, hangPaths, hangAlwaysPaths }) => {
    localStorage.setItem("tearoom.remote", JSON.stringify({ baseUrl: base, token: "tok", workspace: "demo" }));
    localStorage.setItem("tearoom.pendingSends", "{}");
    if (author) localStorage.setItem("tearoom.author", author);
    if (!keep) {
      const native = window.setInterval;
      window.setInterval = (fn, ms, ...args) => (ms === 2500 ? 0 : native(fn, ms, ...args));
    }
    if (hangPaths.length || hangAlwaysPaths.length) {
      const nativeFetch = window.fetch.bind(window);
      const remaining = new Set(hangPaths);
      const always = new Set(hangAlwaysPaths);
      window.fetch = async (input, options) => {
        const response = await nativeFetch(input, options);
        const path = new URL(input, window.location.href).pathname;
        if (!always.has(path) && !remaining.delete(path)) return response;
        return new Response(new ReadableStream({
          start(controller) {
            options?.signal?.addEventListener("abort", () => {
              controller.error(new DOMException("Aborted", "AbortError"));
            }, { once: true });
          },
        }), { status: response.status, headers: response.headers });
      };
    }
  }, {
    base: BASE,
    keep: keepInterval,
    author: savedAuthor,
    hangPaths: [hangSend && "/v1/send"].filter(Boolean),
    hangAlwaysPaths: [hangRecords && "/v1/records"].filter(Boolean),
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  const calls = [];
  const sends = [];
  const savedRecords = [];
  let plan = [];
  let recordsPlan = [];
  let sendPlan = [];
  await page.route("**/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/v1/rooms") {
      calls.push(calls.length + 1);
      const step = plan.shift() || { status: 200 };
      if (step.delay) await sleep(step.delay);
      if (step.fail) return route.abort("failed");
      return route.fulfill({ status: step.status, contentType: "application/json", body: JSON.stringify(step.body || { rooms }) });
    }
    if (path === "/v1/records") {
      const after = Number(new URL(route.request().url()).searchParams.get("after") || 0);
      const step = recordsPlan.shift() || {};
      if (step.delay) await sleep(step.delay);
      if (step.fail) return route.abort("failed");
      return route.fulfill({
        status: step.status || 200,
        contentType: "application/json",
        body: JSON.stringify(step.body || { records: savedRecords.filter(({ seq }) => seq > after) }),
      });
    }
    if (path === "/v1/send" && route.request().method() === "POST") {
      const payload = route.request().postDataJSON();
      sends.push(payload);
      let saved = savedRecords.find((record) => record.key === payload.key);
      if (!saved) {
        saved = {
          key: payload.key,
          room: payload.room,
          seq: savedRecords.length + 1,
          at: new Date().toISOString(),
          author: payload.author,
          content: { text: payload.text, mentions: payload.to },
        };
        savedRecords.push(saved);
      }
      const step = sendPlan.shift() || {};
      if (step.drop) return route.abort("failed");
      return route.fulfill({ status: step.status || 200, json: step.body || { record: saved } });
    }
    return route.fulfill({ status: 404, contentType: "application/json", body: JSON.stringify({ error: "unknown route" }) });
  });
  const visible = (sel) => page.locator(sel).isVisible();
  const fire = async (count) => {
    await page.evaluate((n) => {
      for (let i = 0; i < n; i += 1) document.dispatchEvent(new Event("visibilitychange"));
    }, count);
  };
  try {
    await page.goto(BASE);
    await page.locator("#app").waitFor({ state: "visible", timeout: 5000 });
    await page.waitForTimeout(350);
    check(`${name}: baseline`, (await visible("#app")) && (await page.textContent("#room-name")) === "Main");
    const composerHeight = await page.locator("#text").evaluate((node) => ({
      height: node.getBoundingClientRect().height,
      lineHeight: Number.parseFloat(getComputedStyle(node).lineHeight),
    }));
    check(
      `${name}: baseline composer has a visible line`,
      composerHeight.height >= composerHeight.lineHeight,
      JSON.stringify(composerHeight),
    );
    await body({
      page, calls, sends, savedRecords, visible, fire,
      arm: (steps) => { plan = steps; },
      armRecords: (steps) => { recordsPlan = steps; },
      armSend: (steps) => { sendPlan = steps; },
    });
    check(`${name}: no page errors`, errors.length === 0, errors.join(" | "));
  } catch (error) {
    check(`${name}: completed`, false, String(error?.stack || error));
  } finally {
    await browser.close();
  }
}

console.log(`phone-poll: ui=${UI} chrome=${browserLaunch.executablePath || "playwright default"}\n`);

// 1. Older request fails late; newer request succeeds fast. The newer success
//    is the current state, so the stale failure must not hide the app.
await scenario("stale failure after newer success", { keepInterval: false }, async ({ calls, visible, fire, arm }) => {
  arm([{ delay: 1200, fail: true }, { delay: 60, status: 200 }]);
  await fire(2);
  await sleep(1500);
  check(
    "overlapping poll: a stale failed response does not hide the app after a newer success",
    (await visible("#app")) && !(await visible("#gate")),
    `app=${await visible("#app")} gate=${await visible("#gate")} calls=${calls.length}`,
  );
});

// 2. Reverse the order: older success arrives late, newer request fails fast.
//    The newer failure's gate must not be cleared by the stale success.
await scenario("stale success after newer failure", { keepInterval: false }, async ({ calls, visible, fire, arm }) => {
  arm([{ delay: 1200, status: 200 }, { delay: 60, status: 500, body: { error: "local failure" } }]);
  await fire(2);
  await sleep(400);
  const gateAfterFreshFailure = await visible("#gate");
  await sleep(1200);
  check(
    "overlapping poll: a stale successful response does not clear a newer failure gate",
    gateAfterFreshFailure && (await visible("#gate")) && !(await visible("#app")),
    `gate@400ms=${gateAfterFreshFailure} gate@1600ms=${await visible("#gate")} app=${await visible("#app")} calls=${calls.length}`,
  );
});

// 3. Production interval kept: one visibility poll fails 3.7 s late while the
//    2500 ms interval poll succeeds first. The older failure must not hide the
//    newer state.
await scenario("visibility poll plus production interval", { keepInterval: true }, async ({ calls, visible, fire, arm }) => {
  arm([{ delay: 3700, fail: true }]);
  await fire(1);
  await sleep(4400);
  check(
    "visibility poll + interval: the older failed poll does not hide the newer success",
    (await visible("#app")) && !(await visible("#gate")),
    `app=${await visible("#app")} gate=${await visible("#gate")} calls=${calls.length}`,
  );
});

await scenario("records failure stays in the Room", { keepInterval: false }, async ({ page, visible, fire, armRecords }) => {
  armRecords([{ status: 500, body: { error: "records unavailable" } }]);
  await fire(1);
  await page.locator("#stream-status[data-state=error]").waitFor({ state: "visible", timeout: 5000 });
  check(
    "records failure: the narrow Room remains visible with an error status",
    (await visible("#app")) && (await visible("#room-panel")) &&
      /Read failed/.test(await page.textContent("#stream-status")),
  );
  armRecords([{}]);
  await fire(1);
  await page.locator("#stream-status[data-state=error]").waitFor({ state: "hidden", timeout: 5000 });
  check(
    "records recovery: the error status clears without leaving the Room",
    (await visible("#app")) && (await visible("#room-panel")) && !(await visible("#stream-status")),
  );
});

await scenario("persistent records hang times out", { keepInterval: true, hangRecords: true }, async ({ page, visible }) => {
  await page.locator("#stream-status[data-state=error]").waitFor({ state: "visible", timeout: 16000 });
  check(
    "persistent records hang: timeout eventually exposes a retry status",
    (await visible("#app")) && (await visible("#room-panel")) &&
      /Read failed/.test(await page.textContent("#stream-status")),
  );
});

// A request can save before its response is lost. The LAN transport keeps the
// exact payload key, and the service deduplicates the retry to one record.
await scenario("lost response retry", {}, async ({ page, sends, savedRecords, armSend }) => {
  const text = "Retry after the response was lost.";
  const message = page.getByRole("textbox", { name: "Message" });
  const send = page.getByRole("button", { name: "Send message" });
  armSend([{ drop: true }, {}]);
  await message.fill(text);
  await send.tap();
  await page.locator("#compose-error").waitFor({ state: "visible", timeout: 5000 });
  const firstKey = sends[0]?.key;
  check(
    "lost response: the failed send keeps its draft and key",
    sends.length === 1 && typeof firstKey === "string" && firstKey.length > 0 &&
      (await message.inputValue()) === text,
    JSON.stringify(sends),
  );
  await Promise.all([
    page.waitForResponse((response) => response.url() === `${BASE}/v1/send`),
    send.tap(),
  ]);
  await page.getByText(text, { exact: true }).waitFor({ timeout: 5000 });
  check(
    "lost response: retry reuses the key and renders one saved record",
    sends.length === 2 && typeof sends[1].key === "string" && sends[1].key.length > 0 &&
      sends[1].key === firstKey && savedRecords.length === 1 &&
      (await message.inputValue()) === "",
    JSON.stringify({ sends, savedRecords }),
  );
});

await scenario("hung response retry", { keepInterval: false, hangSend: true }, async ({ page, sends, savedRecords }) => {
  const text = "Retry after the response body hangs.";
  const message = page.getByRole("textbox", { name: "Message" });
  const send = page.getByRole("button", { name: "Send message" });
  await message.fill(text);
  await send.tap();
  await page.locator("#compose-error").waitFor({ state: "visible", timeout: 15000 });
  const firstKey = sends[0]?.key;
  check(
    "hung response: timeout keeps the draft and idempotency key",
    sends.length === 1 && typeof firstKey === "string" && firstKey.length > 0 &&
      (await message.inputValue()) === text,
    JSON.stringify(sends),
  );
  await Promise.all([
    page.waitForResponse((response) => response.url() === `${BASE}/v1/send`),
    send.tap(),
  ]);
  await page.getByText(text, { exact: true }).waitFor({ timeout: 5000 });
  check(
    "hung response: retry reuses the key and renders one saved record",
    sends.length === 2 && sends[1].key === firstKey && savedRecords.length === 1 &&
      (await message.inputValue()) === "",
    JSON.stringify({ sends, savedRecords }),
  );
});

await scenario("composer with a cached sender", { savedAuthor: "Casey" }, async ({ page, sends }) => {
  const message = page.getByRole("textbox", { name: "Message" });
  const option = page.locator("#mention-options").getByText("@worker", { exact: true });
  const chip = page.locator("#selected-recipients").getByRole("button", { name: /worker/ });
  const send = page.getByRole("button", { name: "Send message" });

  await message.fill("Review this @w");
  await option.waitFor({ state: "visible", timeout: 5000 });
  await message.press("Enter");
  await chip.waitFor({ state: "visible", timeout: 5000 });
  check("Enter selects the recipient without sending", sends.length === 0);
  await chip.tap();
  await chip.waitFor({ state: "hidden", timeout: 5000 });

  await message.fill("Review this @w");
  await option.tap({ timeout: 5000 });
  await chip.waitFor({ state: "visible", timeout: 5000 });
  await Promise.all([
    page.waitForResponse((response) => response.url() === `${BASE}/v1/send`),
    send.tap(),
  ]);
  check(
    "tap selects a recipient and sends it once with the cached sender",
    sends.length === 1 && sends[0].author === "Casey" &&
      sends[0].to.length === 1 && sends[0].to[0] === "worker" && sends[0].text.trimEnd() === "Review this",
    JSON.stringify(sends),
  );
});

await scenario("composer with no cached sender", {}, async ({ page, sends, visible }) => {
  const text = "Email person@worker.example or write (@worker).";
  const message = page.getByRole("textbox", { name: "Message" });
  await message.fill("Email person@w");
  check("an email prefix does not open recipient suggestions", !(await visible("#mention-options")));
  await message.fill(text);
  await Promise.all([
    page.waitForResponse((response) => response.url() === `${BASE}/v1/send`),
    page.getByRole("button", { name: "Send message" }).tap(),
  ]);
  check(
    "literal text is sent unchanged without recipients using the default sender",
    sends.length === 1 && sends[0].author === "me" && sends[0].to.length === 0 && sends[0].text === text,
    JSON.stringify(sends),
  );
});

await scenario("navigation keeps drafts with their room", {}, async ({ page, calls, visible, fire, arm }) => {
  const message = page.getByRole("textbox", { name: "Message" });
  const back = page.getByRole("button", { name: "Back to the room list" });
  const chip = page.getByRole("button", { name: "Remove @worker" });
  await message.fill("Review this @w");
  await message.press("Enter");
  await chip.waitFor({ state: "visible" });
  await back.click();
  const before = calls.length;
  await fire(1);
  await page.waitForTimeout(150);
  check("refresh after Back leaves the only room closed", calls.length > before && !(await visible("#room-panel")));

  const twoRooms = { status: 200, body: { rooms: [...rooms, { ...rooms[0], id: "other", name: "Other" }] } };
  arm([twoRooms]);
  await fire(1);
  await page.getByRole("button", { name: /Other/ }).click();
  check("a different room opens with an empty composer", (await message.inputValue()) === "" && !(await chip.isVisible()));
  await message.fill("Separate draft");
  await back.click();
  await page.getByRole("button", { name: /Main/ }).click();
  check("the original room restores text and explicit recipient", (await message.inputValue()).trimEnd() === "Review this" && await chip.isVisible());

  arm([twoRooms]);
  const restored = page.waitForResponse((response) => {
    const url = new URL(response.url());
    return url.pathname === "/v1/records" && url.searchParams.get("room") === "main" &&
      url.searchParams.get("after") === "0";
  });
  await Promise.all([page.reload(), restored]);
  check("reopening restores the saved room and requests history from the beginning", (await page.textContent("#room-name")) === "Main");

  await back.click();
  arm([twoRooms]);
  await Promise.all([page.reload(), page.waitForResponse((response) => new URL(response.url()).pathname === "/v1/rooms")]);
  await page.getByRole("button", { name: /Main/ }).waitFor();
  check("returning to the list clears the saved room", !(await visible("#room-panel")));
});

server.close();
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} passed; ${failed.length} failed`);
process.exit(failed.length ? 1 : 0);
