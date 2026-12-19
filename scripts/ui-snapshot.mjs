// Deterministic mock visual-readback snapshot generator for Tearoom's desktop and mobile UI.
// Usage: node scripts/ui-snapshot.mjs [--out target/ui-snapshots] [--scene <filter>] [--ui app/dist]
import { mkdir } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { browserOptions, loadChromium, startUiServer } from "./browser-support.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");

function parseArgs(argv) {
  const opts = { out: join(root, "target", "ui-snapshots"), scene: "", ui: join(root, "app", "dist") };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--out" && argv[i + 1]) opts.out = resolve(argv[++i]);
    else if (arg === "--scene" && argv[i + 1]) opts.scene = argv[++i].toLowerCase();
    else if (arg === "--ui" && argv[i + 1]) opts.ui = resolve(argv[++i]);
  }
  return opts;
}

function makeFixture(appearance = "dark") {
  const now = Date.now();
  const iso = (hoursAgo) => new Date(now - hoursAgo * 3_600_000).toISOString();
  const agents = [
    { id: "claude", name: "Claude Code", command: ["claude"], baseCommand: ["claude"], installed: true, readiness: "ready" },
    { id: "codex", name: "Codex CLI", command: ["codex"], baseCommand: ["codex"], installed: true, readiness: "ready" },
    { id: "pi", name: "Pi", command: ["pi"], baseCommand: ["pi"], installed: true, readiness: "ready" },
    { id: "gemini", name: "Gemini CLI", command: ["gemini"], baseCommand: ["gemini"], installed: true, readiness: "ready" },
  ];
  const tasksCore = [
    {
      id: "t-1", number: 14, projectId: "proj-core", title: "Choose sidebar navigation hierarchy",
      description: "Align Bot, Project, and Needs you flows across desktop and mobile without duplicating the Task Board.",
      status: "waiting", tags: ["ux"], assignees: ["bot-ada"],
      openAsks: [{ seq: 2, author: "bot-ada", text: "Pick the default sidebar task disclosure mode:", options: ["Keep Time/Label tree, hide Done by default", "Flat active tasks only"] }],
      needsYou: [{ reason: "ask", seq: 2 }], workers: { active: 0, settled: 1 }, updated: iso(0.2), created: iso(3),
    },
    {
      id: "t-2", number: 15, projectId: "proj-core", title: "Refactor task tree keyboard navigation and scroll indicators",
      status: "in_progress", tags: ["ui"], assignees: ["bot-luna"], openAsks: [], needsYou: [],
      workers: { active: 2, running: 2, settled: 0 }, updated: iso(0.1), created: iso(4),
    },
    {
      id: "t-3", number: 12, projectId: "proj-core", title: "Audit token contrast in light mode",
      status: "in_progress", tags: ["ui"], assignees: ["bot-kai"], openAsks: [], needsYou: [],
      workers: { active: 0, settled: 1 }, updated: iso(5), created: iso(8),
    },
    {
      id: "t-4", number: 11, projectId: "proj-core", title: "Fix drag-and-drop edge drop target",
      status: "todo", tags: ["infra"], assignees: [], openAsks: [], needsYou: [],
      workers: { active: 0, settled: 0 }, updated: iso(26), created: iso(30),
    },
    {
      id: "t-5", number: 10, projectId: "proj-core", title: "Add matte pebble avatar animations",
      status: "delivered", tags: ["ui"], assignees: ["bot-ada"], openAsks: [], needsYou: [],
      workers: { active: 0, settled: 2 }, updated: iso(28), created: iso(32),
    },
    {
      id: "t-6", number: 9, projectId: "proj-core", title: "Migrate desktop renderer to React 19",
      status: "delivered", tags: ["infra"], assignees: ["bot-luna"], openAsks: [], needsYou: [],
      workers: { active: 0, settled: 4 }, updated: iso(72), created: iso(96),
    },
    {
      id: "t-7", number: 8, projectId: "proj-core", title: "Unify context menu surface",
      status: "delivered", tags: ["ui"], assignees: ["bot-kai"], openAsks: [], needsYou: [],
      workers: { active: 0, settled: 1 }, updated: iso(80), created: iso(100),
    },
  ];
  const snapshot = {
    initialized: true,
    home: "/Users/owner/.tearoom",
    workspaceTags: ["ui", "ux", "infra", "docs"],
    bots: [
      {
        id: "bot-ada", name: "Ada", directProjectId: "dp-ada", command: ["claude"],
        status: { state: "working" }, activity: "Reviewing sidebar layout",
        openAskCount: 1, openAsks: [{ seq: 2, author: "bot-ada", text: "Approve the single-line sidebar hierarchy?" }],
        unread: 0, attention: "", activeCount: 1,
        threads: [{ id: "dp-ada", title: "Main", kind: "main", live: true, status: { state: "working" }, activity: "Reviewing sidebar layout", openAskCount: 1, unread: 0, attention: "", recordCount: 2 }],
      },
      {
        id: "bot-luna", name: "Luna", directProjectId: "dp-luna", command: ["codex"],
        status: { state: "working" }, activity: "Running Playwright checks",
        openAskCount: 0, openAsks: [], unread: 0, attention: "", activeCount: 2,
        threads: [{ id: "dp-luna", title: "Main", kind: "main", live: true, status: { state: "working" }, activity: "Running Playwright checks", openAskCount: 0, unread: 0, attention: "", recordCount: 4 }],
      },
      {
        id: "bot-kai", name: "Kai", directProjectId: "dp-kai", command: ["pi"],
        status: { state: "idle" }, lastActivityAt: iso(0.3), openAskCount: 0, openAsks: [], unread: 0, attention: "", activeCount: 0,
        threads: [{ id: "dp-kai", title: "Main", kind: "main", live: true, status: { state: "idle" }, openAskCount: 0, unread: 0, attention: "", recordCount: 2 }],
      },
      {
        id: "bot-milo", name: "Milo Research & Ops", directProjectId: "dp-milo", command: ["gemini"],
        status: null, lastActivityAt: iso(26), openAskCount: 0, openAsks: [], unread: 0, attention: "", activeCount: 0,
        threads: [{ id: "dp-milo", title: "Main", kind: "main", live: false, status: null, openAskCount: 0, unread: 0, attention: "", recordCount: 0 }],
      },
    ],
    projects: [
      {
        id: "proj-core", number: 1, title: "Tearoom Desktop", description: "Main desktop workspace polish", bots: [],
        needsYou: [{ reason: "ask", task: "t-1", seq: 2 }],
        counts: { needsYou: 1, todo: 1, inProgress: 2, waiting: 1, delivered: 3, canceled: 0, activeWorkers: 2 },
        tasks: tasksCore,
      },
      {
        id: "proj-harness", number: 2, title: "075 Release Harness", description: "", bots: [],
        needsYou: [],
        counts: { needsYou: 0, todo: 1, inProgress: 1, waiting: 0, delivered: 1, canceled: 0, activeWorkers: 1 },
        tasks: [
          { id: "t-20", number: 20, projectId: "proj-harness", title: "Verify DMG notarization on macOS", status: "in_progress", tags: ["infra"], assignees: ["bot-luna"], openAsks: [], needsYou: [], workers: { active: 1, running: 1, settled: 0 }, updated: iso(0.5), created: iso(2) },
          { id: "t-21", number: 21, projectId: "proj-harness", title: "Publish release notes draft", status: "todo", tags: ["docs"], assignees: [], openAsks: [], needsYou: [], workers: { active: 0, settled: 0 }, updated: iso(27), created: iso(30) },
          { id: "t-22", number: 22, projectId: "proj-harness", title: "Check Linux tarball checksums", status: "delivered", tags: ["infra"], assignees: ["bot-kai"], openAsks: [], needsYou: [], workers: { active: 0, settled: 1 }, updated: iso(90), created: iso(96) },
        ],
      },
      {
        id: "proj-notes", number: 3, title: "Product Research & Strategy Notes", description: "", bots: [],
        needsYou: [],
        counts: { needsYou: 0, todo: 2, inProgress: 0, waiting: 0, delivered: 0, canceled: 0, activeWorkers: 0 },
        tasks: [
          { id: "t-30", number: 30, projectId: "proj-notes", title: "Compare Linear, Raycast, and Cursor rails", status: "todo", tags: ["docs"], assignees: [], openAsks: [], needsYou: [], workers: { active: 0, settled: 0 }, updated: iso(50), created: iso(50) },
          { id: "t-31", number: 31, projectId: "proj-notes", title: "Draft onboarding empty state copy", status: "todo", tags: ["docs"], assignees: [], openAsks: [], needsYou: [], workers: { active: 0, settled: 0 }, updated: iso(60), created: iso(60) },
        ],
      },
    ],
    runningWakes: [],
    workerPolicy: { defaultAgent: "pi", priority: ["pi"], allowCustomCommand: false, agents: {} },
    theme: { appearance, theme: "celadon" },
    serviceError: null,
  };

  const remoteHosts = [
    { workspaceId: "ws-devbox", label: "Devbox", origin: "http://100.64.0.2:7761" },
    { workspaceId: "ws-staging", label: "Staging", origin: "http://100.64.0.3:7761" },
  ];
  const remoteSnapshot = {
    ...snapshot,
    bots: [
      {
        id: "bot-ada-r", name: "Ada", directProjectId: "dp-ada-r", command: ["claude"],
        status: { state: "idle" }, lastActivityAt: iso(4), openAskCount: 0, openAsks: [], unread: 0, attention: "", activeCount: 0,
        threads: [{ id: "dp-ada-r", title: "Main", kind: "main", live: true, status: { state: "idle" }, openAskCount: 0, unread: 0, attention: "", recordCount: 1 }],
      },
      {
        id: "bot-ops", name: "ServerOps", directProjectId: "dp-ops", command: ["codex"],
        status: { state: "working" }, activity: "Checking cron", openAskCount: 0, openAsks: [], unread: 0, attention: "", activeCount: 1,
        threads: [{ id: "dp-ops", title: "Main", kind: "main", live: true, status: { state: "working" }, openAskCount: 0, unread: 0, attention: "", recordCount: 3 }],
      },
    ],
    projects: [
      {
        id: "proj-core-r", number: 1, title: "Tearoom Desktop", description: "", bots: [],
        needsYou: [{ reason: "blocked", task: "t-r1" }],
        counts: { needsYou: 1, todo: 0, inProgress: 1, waiting: 0, delivered: 0, canceled: 0, activeWorkers: 1 },
        tasks: [
          { id: "t-r1", number: 3, projectId: "proj-core-r", title: "Unblock SSH login in worker", status: "in_progress", tags: ["infra"], assignees: ["bot-ops"], openAsks: [], needsYou: [{ reason: "blocked" }], workers: { active: 1, running: 1, settled: 0 }, updated: iso(0.1), created: iso(1) },
        ],
      },
    ],
  };

  const projectRecords = {
    "dp-ada": [
      { scope_id: "dp-ada", seq: 1, author: "owner", at: iso(1), content: { text: "Audit the sidebar flow and update #14 with options." } },
      { scope_id: "dp-ada", seq: 2, author: "bot-ada", at: iso(0.4), content: { text: "Reviewed #14 and #15. Ready to apply the unified single-line sidebar once you confirm.", mentions: ["owner"], ask: { options: ["Ship single-line rail", "Keep two-line Bot status"] } } },
    ],
  };
  const taskRecords = {
    "t-1": [
      { scope_id: "t-1", seq: 1, author: "owner", at: iso(3), content: { kind: "task_created", title: "Choose sidebar navigation hierarchy" } },
      { scope_id: "t-1", seq: 2, author: "bot-ada", at: iso(0.2), content: { text: "Should non-current Projects stay collapsed by default and hide completed Tasks?", mentions: ["owner"], ask: { options: ["Yes — collapse non-current and hide Done", "No — expand active Projects"] } } },
    ],
  };

  return { agents: { agents, templates: [] }, snapshot, remoteHosts, remoteSnapshot, projectRecords, taskRecords };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  await mkdir(opts.out, { recursive: true });
  const chromium = await loadChromium("ui-snapshot");
  const { server, baseUrl } = await startUiServer(opts.ui);
  const browser = await chromium.launch(browserOptions(chromium));
  const errors = [];

  async function runScene(name, { viewport = { width: 1280, height: 820 }, appearance = "dark", multi = false, platform = "macos-desktop", clipRail = false, act }) {
    if (opts.scene && !name.toLowerCase().includes(opts.scene)) return null;
    const fixture = makeFixture(appearance);
    const context = await browser.newContext({ viewport, colorScheme: appearance });
    await context.addInitScript(({ fixture, multi }) => {
      const handle = (snap, cmd, args) => {
        if (cmd === "workspace_snapshot") return snap;
        if (cmd === "available_agents") return fixture.agents;
        if (cmd === "host_list") return multi ? fixture.remoteHosts : [];
        if (cmd === "project_detail") {
          const p = snap.projects.find((x) => x.id === args?.project);
          if (p) return { ...p, botSessions: [], openWakes: [] };
          const ownerBot = snap.bots.find((b) => b.directProjectId === args?.project);
          return {
            id: args?.project || "dp-ada", number: 0, title: "Main", bots: ownerBot ? [ownerBot.id] : ["bot-ada"],
            created: "", projectDir: "", filesDir: "", needsYou: [], joinRecipe: "",
            openAsks: ownerBot?.openAsks || [],
            counts: { needsYou: 0, activeWorkers: 0, todo: 0, inProgress: 0, waiting: 0, delivered: 0, canceled: 0 },
            tasks: [], botSessions: ownerBot ? [{ bot: ownerBot.id, live: true, status: ownerBot.status?.state || "idle", activity: ownerBot.activity || "" }] : [], openWakes: [],
          };
        }
        if (cmd === "project_records") return { records: fixture.projectRecords[args?.project] || [] };
        if (cmd === "task_detail") {
          const task = snap.projects.flatMap((p) => p.tasks).find((t) => t.id === args?.task);
          return task ? { ...task, botSessions: [], workers: [], waitingWake: null } : null;
        }
        if (cmd === "task_records") return { records: fixture.taskRecords[args?.task] || [] };
        if (cmd === "worker_list") return { workers: [] };
        return null;
      };
      window.__TAURI_INTERNALS__ = {
        invoke: async (cmd, args) => {
          if (cmd === "host_rpc") {
            if (args?.workspaceId === "ws-devbox") return handle(fixture.remoteSnapshot, args.command, args.args);
            throw new Error("Offline");
          }
          return handle(fixture.snapshot, cmd, args);
        },
        transformCallback: () => 0,
      };
    }, { fixture, multi });

    const page = await context.newPage();
    page.on("pageerror", (err) => errors.push(`${name}: ${err.message}`));
    await page.goto(baseUrl);
    if (platform) await page.evaluate((p) => { document.documentElement.dataset.platform = p; }, platform);
    await page.waitForSelector(viewport.width <= 768 ? "#mobile-nav-toggle" : "#workspace-rail", { timeout: 8000 });
    await page.waitForTimeout(300);
    if (act) await act(page);
    await page.waitForTimeout(200);
    const outPath = join(opts.out, name);
    const clip = clipRail
      ? await page.locator("#workspace-rail").boundingBox().then((b) => (b ? { x: 0, y: 0, width: Math.ceil(b.width) + 20, height: viewport.height } : undefined))
      : undefined;
    await page.screenshot({ path: outPath, clip });
    await context.close();
    console.log(outPath);
    return outPath;
  }

  try {
    const selectCore = async (page) => {
      await page.locator('#rail-projects [data-project-id="proj-core"]').first().click();
    };
    await runScene("01-dark-project.png", { appearance: "dark", act: selectCore });
    await runScene("02-light-project.png", { appearance: "light", act: selectCore });
    await runScene("03-dark-multihost.png", { appearance: "dark", multi: true, act: selectCore });
    await runScene("04-dark-bot-chat.png", {
      appearance: "dark",
      act: async (page) => { await page.locator('#rail-bots [data-bot-id="bot-ada"]').first().click(); },
    });
    await runScene("05-dark-task-peek.png", {
      appearance: "dark",
      act: async (page) => {
        await selectCore(page);
        await page.locator('[data-rail-task-id="t-1"]').first().click();
        await page.waitForSelector("#side-peek:not([hidden])");
      },
    });
    await runScene("06-dark-rail-collapsed.png", {
      viewport: { width: 1080, height: 820 },
      appearance: "dark",
      act: async (page) => {
        await selectCore(page);
        await page.locator("#rail-collapse-btn").click({ force: true });
        await page.waitForSelector("#rail-expand-btn");
      },
    });
    await runScene("07-dark-rail-crop.png", {
      appearance: "dark",
      clipRail: true,
      act: selectCore,
    });
    await runScene("08-light-rail-crop.png", {
      appearance: "light",
      clipRail: true,
      act: selectCore,
    });
    await runScene("09-mobile-rail.png", {
      viewport: { width: 390, height: 844 },
      appearance: "dark",
      platform: "",
      act: async (page) => {
        await page.locator("#mobile-nav-toggle").click();
        await page.waitForSelector("#workspace-rail");
      },
    });
    await runScene("10-dark-rail-label-crop.png", {
      appearance: "dark",
      clipRail: true,
      act: async (page) => {
        await selectCore(page);
        await page.locator(".rail-view-trigger").click({ force: true });
        await page.locator('.rail-view-menu [role="menuitem"]', { hasText: "Label" }).click();
        await page.waitForSelector('[data-rail-group^="label:"]');
      },
    });
  } finally {
    await browser.close();
    server.close();
  }

  if (errors.length) {
    console.error("Snapshot errors:\n" + errors.join("\n"));
    process.exit(1);
  }
}

await main();
