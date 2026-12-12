// Browser transport contract for unavailable desktop Remote terminals.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server, httpOpenTerminal;
before(async () => {
  server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
  ({ httpOpenTerminal } = await server.ssrLoadModule("/src/ipc/httpTransport.ts"));
});
after(() => server.close());

test("unavailable terminal endpoint explains the remote limitation", async () => {
  const original = globalThis.fetch;
  globalThis.fetch = async () => new Response(null, { status: 404 });
  try {
    await assert.rejects(httpOpenTerminal({}, 80, 24, {}), /Terminal access is not available through this remote connection/);
  } finally { globalThis.fetch = original; }
});
