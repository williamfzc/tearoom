// Browser transport contract for unavailable desktop Remote terminals.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server, httpOpenTerminal, httpGetSession, httpRpc, onDisconnect, formatDisconnectMessage, HttpTransportError;
before(async () => {
  server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
  ({ httpOpenTerminal, httpGetSession, httpRpc, onDisconnect, formatDisconnectMessage, HttpTransportError } = await server.ssrLoadModule("/src/ipc/httpTransport.ts"));
});
after(() => server.close());

test("unavailable terminal endpoint explains the remote limitation", async () => {
  const original = globalThis.fetch;
  globalThis.fetch = async () => new Response(null, { status: 404 });
  try {
    await assert.rejects(httpOpenTerminal({}, 80, 24, {}), /Terminal access is not available through this remote connection/);
  } finally { globalThis.fetch = original; }
});

test("503 Remote access is off notifies disconnect listeners and throws off error", async () => {
  const original = globalThis.fetch;
  const events = [];
  const off = onDisconnect((info) => events.push(info));
  globalThis.fetch = async () => new Response(JSON.stringify({ error: "Remote access is off." }), { status: 503 });
  try {
    await assert.rejects(
      httpGetSession(),
      (err) => err instanceof HttpTransportError && err.kind === "off" && err.status === 503 && /Turn it on in Settings/.test(formatDisconnectMessage(err)),
    );
    await assert.rejects(
      httpRpc("workspace_snapshot"),
      (err) => err instanceof HttpTransportError && err.kind === "off" && err.status === 503,
    );
    assert.equal(events.length, 2);
    assert.equal(events[0].reason, "off");
  } finally {
    off();
    globalThis.fetch = original;
  }
});

test("network failure notifies disconnect listeners and throws network error", async () => {
  const original = globalThis.fetch;
  const events = [];
  const off = onDisconnect((info) => events.push(info));
  globalThis.fetch = async () => { throw new TypeError("Failed to fetch"); };
  try {
    await assert.rejects(
      httpGetSession(),
      (err) => err instanceof HttpTransportError && err.kind === "network" && /Connection lost/.test(formatDisconnectMessage(err)),
    );
    assert.equal(events.length, 1);
    assert.equal(events[0].reason, "network");
  } finally {
    off();
    globalThis.fetch = original;
  }
});
