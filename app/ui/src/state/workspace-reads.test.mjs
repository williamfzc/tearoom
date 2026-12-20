// Regression tests for home-qualified reads and superseded responses.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server, createHostReadVersions, hostTransport;
before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false }, appType: "custom", logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ createHostReadVersions } = await server.ssrLoadModule("/src/state/workspace-reads.ts"));
  ({ hostTransport } = await server.ssrLoadModule("/src/ipc/hostTransport.ts"));
});
after(() => server.close());

test("a foreground read supersedes an older background result only for that home", async () => {
  const versions = createHostReadVersions();
  const old = versions.begin("remote");
  const other = versions.begin("local");
  let finish;
  const stale = new Promise((resolve) => { finish = resolve; }).then(() => old() ? "published" : "discarded");
  const latest = versions.begin("remote");
  finish();
  assert.equal(await stale, "discarded");
  assert.equal(latest(), true);
  assert.equal(other(), true);
  versions.reset();
  assert.equal(latest(), false);
  assert.equal(other(), false);
});

test("Bot and schedule mutations retain the originating home after navigation", async () => {
  const calls = [];
  const remote = hostTransport("remote", async (...args) => { calls.push(args); });
  await remote.botUpdate({ bot: "same-id", name: "new" });
  await remote.botDelete({ bot: "same-id", confirm: true });
  await remote.wakeCancel({ project: "same-id", wakeSeq: 1 });
  assert.deepEqual(calls.map(([host, command]) => [host, command]), [
    ["remote", "bot_update"], ["remote", "bot_delete"], ["remote", "wake_cancel"],
  ]);
});
