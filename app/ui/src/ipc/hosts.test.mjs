/**
 * Unit tests for desktop multi-host transport routing and active host switching.
 *   node --test src/ipc/hosts.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let calls = [];
let getActiveHost;
let setActiveHost;
let subscribeHostRemoved;
let transport;

before(async () => {
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        calls.push({ command, args });
        return { ok: true };
      },
    },
  };
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ getActiveHost, setActiveHost, subscribeHostRemoved } = await server.ssrLoadModule("/src/ipc/hosts.ts"));
  ({ transport } = await server.ssrLoadModule("/src/ipc/transport.ts"));
});

after(() => server.close());

test("desktop transport routes local calls to IPC, remote-host calls to host_rpc, and explicit forHost independently", async () => {
  calls = [];
  setActiveHost({ kind: "local" });
  assert.equal(getActiveHost().kind, "local");
  assert.equal(transport.capabilities.openFiles, true);
  assert.equal(transport.capabilities.localRemoteControl, true);

  await transport.snapshot();
  assert.deepEqual(calls.at(-1), { command: "workspace_snapshot", args: undefined });

  // Explicit forHost routes directly to the named host without changing activeHost.
  await transport.forHost("ws-devbox").snapshot();
  assert.deepEqual(calls.at(-1), {
    command: "host_rpc",
    args: { workspaceId: "ws-devbox", command: "workspace_snapshot", args: {} },
  });
  assert.equal(getActiveHost().kind, "local");

  setActiveHost({ kind: "remote", workspaceId: "ws-devbox", label: "Devbox", origin: "http://100.64.0.2:7761" });
  assert.equal(transport.capabilities.openFiles, false);
  assert.equal(transport.capabilities.localRemoteControl, false);
  assert.equal(transport.capabilities.isRemote, false);
  assert.equal(transport.capabilities.host, "http://100.64.0.2:7761");

  await transport.projectCreate({ title: "Remote P1" });
  assert.deepEqual(calls.at(-1), {
    command: "host_rpc",
    args: { workspaceId: "ws-devbox", command: "project_create", args: { title: "Remote P1" } },
  });

  // Explicit local forHost still routes locally even while activeHost is remote.
  await transport.forHost("local").projectCreate({ title: "Local P2" });
  assert.deepEqual(calls.at(-1), { command: "project_create", args: { title: "Local P2" } });

  const removed = [];
  const unsub = subscribeHostRemoved((id) => removed.push(id));
  await transport.removeHost("ws-devbox");
  unsub();
  assert.equal(getActiveHost().kind, "local");
  assert.deepEqual(removed, ["ws-devbox"]);
});
