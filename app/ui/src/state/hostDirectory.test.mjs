/**
 * Unit tests for multi-host aggregation, ambiguity detection, Needs-you merging,
 * and contextual create-destination rules.
 *   node --test src/state/hostDirectory.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let combineHosts;
let resolveCreateDestination;
let classifyHostError;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ combineHosts, resolveCreateDestination, classifyHostError } = await server.ssrLoadModule("/src/state/hostDirectory.ts"));
});

after(() => server.close());

const mkSnapshot = ({ bots = [], projects = [] } = {}) => ({
  initialized: true,
  home: "/tmp/ws",
  serviceError: null,
  workspaceTags: [],
  workerPolicy: { defaultAgent: "claude", priority: ["claude"], allowCustomCommand: false, agents: {} },
  bots,
  projects,
});

const mkBot = (over = {}) => ({
  id: "bot-1", name: "Ada", command: ["claude"], directProjectId: "p-direct-1",
  home: "/tmp/bots/bot-1", purpose: "", openAskCount: 0, unread: 0, attention: "",
  status: "idle", activeCount: 0, ...over,
});

const mkTask = (over = {}) => ({
  id: "task-1", number: 1, projectId: "proj-1", title: "Ship API", description: "",
  status: "in_progress", statusNote: null, tags: [], assignees: [], openAsks: [],
  created: "", updated: "", filesDir: "", joinRecipe: "",
  workers: { active: 0, settled: 0 }, latestActivity: null, needsYou: [], ...over,
});

const mkProject = (over = {}) => ({
  id: "proj-1", number: 1, title: "Core", bots: [], created: "", projectDir: "",
  filesDir: "", needsYou: [], joinRecipe: "",
  counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 },
  tasks: [], ...over,
});

test("combines Bots, Projects, and Needs you across hosts, detects ambiguous names, and tracks unavailable homes", () => {
  const entries = [
    {
      key: "local", kind: "local", label: "Local", status: "online",
      snapshot: mkSnapshot({
        bots: [mkBot({ id: "b-1", name: "Ada", openAskCount: 1 })],
        projects: [mkProject({ id: "p-1", title: "Core", tasks: [mkTask({ id: "t-1", number: 1, title: "Local task" })] })],
      }),
    },
    {
      key: "ws-devbox", kind: "remote", label: "Devbox", origin: "http://100.64.0.2:7761", status: "online",
      snapshot: mkSnapshot({
        bots: [mkBot({ id: "b-1", name: "ada" }), mkBot({ id: "b-2", name: "Luna" })],
        projects: [
          mkProject({
            id: "p-1", title: "core",
            tasks: [mkTask({ id: "t-1", number: 1, title: "Approve deploy", needsYou: [{ reason: "ask" }], openAsks: [{ seq: 2, author: "b-1", text: "Deploy?" }] })],
          }),
          mkProject({ id: "p-2", title: "Infra" }),
        ],
      }),
    },
    {
      key: "ws-staging", kind: "remote", label: "Staging", origin: "http://100.64.0.3:7761", status: "offline",
      error: "Cannot reach http://100.64.0.3:7761",
    },
  ];

  const combined = combineHosts(entries);
  assert.equal(combined.isMultiHost, true);
  assert.equal(combined.bots.length, 3);
  assert.equal(combined.projects.length, 3);
  assert.equal(combined.unavailable.length, 1);
  assert.equal(combined.unavailable[0].label, "Staging");

  // Same IDs across hosts remain distinct by scoped key, and case-insensitive duplicates are flagged ambiguous.
  assert.equal(combined.bots[0].key, "local:b-1");
  assert.equal(combined.bots[1].key, "ws-devbox:b-1");
  assert.equal(combined.bots[0].ambiguous, true);
  assert.equal(combined.bots[1].ambiguous, true);
  assert.equal(combined.bots[2].ambiguous, false);
  assert.equal(combined.projects[0].ambiguous, true);
  assert.equal(combined.projects[1].ambiguous, true);
  assert.equal(combined.projects[2].ambiguous, false);

  // Combined Needs you includes both Local Bot ask and Devbox Task ask.
  assert.equal(combined.needs.length, 2);
  assert.equal(combined.needs[0].hostKey, "local");
  assert.equal(combined.needs[0].kind, "bot");
  assert.equal(combined.needs[0].title, "@Ada");
  assert.equal(combined.needs[1].hostKey, "ws-devbox");
  assert.equal(combined.needs[1].kind, "task");
  assert.equal(combined.needs[1].projectId, "p-1");
  assert.equal(combined.needs[1].title, "#1 Approve deploy");
});

test("resolveCreateDestination only asks when multi-host ownership is ambiguous", () => {
  const single = [{ key: "local", kind: "local", label: "Local", status: "online" }];
  assert.deepEqual(
    resolveCreateDestination({ kind: "project", entries: single, activeHostKey: "local", routeKind: "empty" }),
    { ask: false, hostKey: "local", projectId: undefined, candidates: single, unavailable: [] },
  );

  const multi = [
    { key: "local", kind: "local", label: "Local", status: "online" },
    { key: "ws-devbox", kind: "remote", label: "Devbox", status: "online" },
    { key: "ws-down", kind: "remote", label: "Down", status: "offline" },
  ];

  // Creating a Task inside a specific Project has unambiguous pinnedHostKey -> never asks.
  const pinned = resolveCreateDestination({
    kind: "task", entries: multi, activeHostKey: "local", routeKind: "project",
    pinnedHostKey: "ws-devbox", pinnedProjectId: "p-1",
  });
  assert.equal(pinned.ask, false);
  assert.equal(pinned.hostKey, "ws-devbox");
  assert.equal(pinned.projectId, "p-1");

  // Creating a Bot/Project from combined rail while viewing Devbox asks with Devbox pre-selected.
  const contextual = resolveCreateDestination({
    kind: "project", entries: multi, activeHostKey: "ws-devbox", routeKind: "project",
  });
  assert.equal(contextual.ask, true);
  assert.equal(contextual.hostKey, "ws-devbox");
  assert.equal(contextual.candidates.length, 2);
  assert.equal(contextual.unavailable.length, 1);

  // Creating from Settings or Empty has no host context -> asks with no pre-selected machine.
  const ambiguous = resolveCreateDestination({
    kind: "bot", entries: multi, activeHostKey: "local", routeKind: "settings",
  });
  assert.equal(ambiguous.ask, true);
  assert.equal(ambiguous.hostKey, null);
});

test("classifyHostError separates mismatch, revoked, and offline errors", () => {
  assert.equal(classifyHostError(new Error("Blocked: http://x now serves workspace `ws-2` instead of `ws-1`.")), "mismatch");
  assert.equal(classifyHostError(new Error("Remote pairing was revoked or expired.")), "revoked");
  assert.equal(classifyHostError(new Error("Cannot reach http://100.64.0.2:7761: connection refused")), "offline");
});
