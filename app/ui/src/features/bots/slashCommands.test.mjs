import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let botSupportsCompact;
let isTemplateCommand;
let summarizeBot;
let withModelArg;
let availableSlashCommands;
let executeSlashCommand;
let parseSlashCommand;
const ipcCalls = [];

before(async () => {
  if (!globalThis.location) globalThis.location = { protocol: "tauri:", hostname: "localhost" };
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (cmd, args) => {
        ipcCalls.push({ cmd, args });
        return { ok: true };
      },
    },
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
    addEventListener() {},
    removeEventListener() {},
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  };
  server = await createServer({
    root: fileURLToPath(new URL("../../..", import.meta.url)),
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ botSupportsCompact, isTemplateCommand, summarizeBot, withModelArg } = await server.ssrLoadModule(
    "/src/features/bots/botCommands.ts",
  ));
  ({ availableSlashCommands, executeSlashCommand, parseSlashCommand } = await server.ssrLoadModule(
    "/src/features/bots/slashCommands.ts",
  ));
});

after(async () => {
  await server?.close();
});

const agents = [
  { id: "claude", name: "Claude Code", kind: "cli", installed: true, configured: true, baseCommand: ["claude"], command: ["claude"] },
  { id: "pi", name: "Pi", kind: "cli", installed: true, configured: true, baseCommand: ["pi"], command: ["pi"] },
  { id: "dsh", name: "DeepSeek CLI", kind: "cli", installed: true, configured: true, baseCommand: ["dsh", "tui"], command: ["dsh", "tui"] },
  { id: "aider", name: "Aider", kind: "cli", installed: true, configured: true, baseCommand: ["aider"], command: ["aider"] },
  { id: "template:my-dsh", name: "my-dsh (hc template)", kind: "template", templateName: "my-dsh", hasTemplate: true, installed: true, configured: true, baseCommand: ["my-dsh"], command: ["my-dsh"] },
];

test("withModelArg preserves flags and replaces existing model flags", () => {
  assert.deepEqual(withModelArg(["claude", "--dangerously-skip-permissions"], "claude-opus-4-6"), ["claude", "--dangerously-skip-permissions", "--model", "claude-opus-4-6"]);
  assert.deepEqual(withModelArg(["pi", "--model", "fast", "--thinking", "high"], "sonnet"), ["pi", "--model", "sonnet", "--thinking", "high"]);
  assert.deepEqual(withModelArg(["dsh", "tui", "--model=deepseek-r1"], "deepseek-chat"), ["dsh", "tui", "--model=deepseek-chat"]);
  assert.deepEqual(withModelArg(["pi", "-m", "old"], "new"), ["pi", "-m", "new"]);
  assert.deepEqual(withModelArg(["pi", "--model", "old"], ""), ["pi"]);
});

test("summarizeBot formats agent name and configured model", () => {
  assert.equal(summarizeBot({ command: ["pi", "--model", "GLM-5.3"] }, agents), "Pi · GLM-5.3");
  assert.equal(summarizeBot({ command: ["dsh", "tui"] }, agents), "DeepSeek CLI");
});

test("parseSlashCommand only intercepts /model, /compact, and /new", () => {
  assert.deepEqual(parseSlashCommand("/model claude-opus-4-6"), { name: "model", arg: "claude-opus-4-6" });
  assert.deepEqual(parseSlashCommand(" /COMPACT focus on tests "), { name: "compact", arg: "focus on tests" });
  assert.deepEqual(parseSlashCommand("/new"), { name: "new", arg: "" });
  assert.equal(parseSlashCommand("/usr/bin/ls"), null);
  assert.equal(parseSlashCommand("/unknown cmd"), null);
  assert.equal(parseSlashCommand("hello /compact"), null);
});

test("botSupportsCompact and availableSlashCommands reflect CLI and session state", () => {
  assert.equal(botSupportsCompact({ command: ["claude"] }, agents), true);
  assert.equal(botSupportsCompact({ command: ["pi"] }, agents), true);
  assert.equal(botSupportsCompact({ command: ["dsh", "tui"] }, agents), true);
  assert.equal(botSupportsCompact({ command: ["aider"] }, agents), false);
  assert.equal(isTemplateCommand({ command: ["my-dsh"] }, agents), true);

  const idleBot = { id: "b1", name: "Ada", command: ["dsh", "tui"], directProjectId: "p1", home: "", purpose: "", openAskCount: 0, unread: 0, attention: "", status: "idle", activeCount: 0 };
  const idleCmds = availableSlashCommands({ bot: idleBot, agents, session: { bot: "b1", panel: "tr-1", live: true, status: "idle", attention: "", unread: 0 } });
  assert.equal(idleCmds.find((c) => c.name === "compact")?.disabledReason, undefined);

  const busyCmds = availableSlashCommands({ bot: idleBot, agents, session: { bot: "b1", panel: "tr-1", live: true, status: "working", attention: "", unread: 0 } });
  assert.match(busyCmds.find((c) => c.name === "compact")?.disabledReason || "", /working/);
});

test("executeSlashCommand dispatches /compact, /model (query + switch), and /new", async () => {
  ipcCalls.length = 0;
  const bot = { id: "b1", name: "Ada", command: ["claude", "--dangerously-skip-permissions", "--model", "claude-sonnet-4-6"], directProjectId: "p1", home: "", purpose: "", openAskCount: 0, unread: 0, attention: "", status: "idle", activeCount: 0 };
  const session = { bot: "b1", panel: "tr-1", live: true, status: "idle", attention: "", unread: 0 };
  const feedback = [];
  let newSessions = 0;
  const run = (text) => executeSlashCommand({
    text, bot, threadId: "p1", agents, session,
    onNewSession: async () => { newSessions += 1; },
    onFeedback: (m) => feedback.push(m),
  });

  assert.equal(await run("/compact keep decisions"), true);
  assert.deepEqual(ipcCalls.at(-1), { cmd: "project_compact", args: { project: "p1", bot: "b1", text: "keep decisions" } });

  assert.equal(await run("/model"), true);
  assert.match(feedback.at(-1), /Configured model: claude-sonnet-4-6/);

  assert.equal(await run("/model claude-opus-4-6"), true);
  assert.deepEqual(ipcCalls.slice(-2), [
    { cmd: "bot_update", args: { bot: "b1", command: ["claude", "--dangerously-skip-permissions", "--model", "claude-opus-4-6"] } },
    { cmd: "project_restart", args: { project: "p1", bot: "b1", confirm: true } },
  ]);

  assert.equal(await run("/new"), true);
  assert.equal(newSessions, 1);

  assert.equal(await run("/usr/local/bin/check"), false);
});
