import assert from "node:assert/strict";
import test from "node:test";
import { createConcurrencyLimiter, parseMcpTarget, resolveMcpTarget } from "./mcpTarget.ts";

test("createConcurrencyLimiter caps peak active calls at maxConcurrent", async () => {
  const limit = createConcurrencyLimiter(8);
  let active = 0;
  let peak = 0;

  const results = await Promise.all(
    Array.from({ length: 20 }, (_, i) =>
      limit(async () => {
        active += 1;
        peak = Math.max(peak, active);
        await new Promise((resolve) => setTimeout(resolve, 10));
        active -= 1;
        return i * 2;
      }),
    ),
  );

  assert.equal(peak, 8);
  assert.equal(active, 0);
  assert.equal(results.length, 20);
  assert.equal(results[19], 38);
});

test("createConcurrencyLimiter releases slot on rejection", async () => {
  const limit = createConcurrencyLimiter(2);
  await assert.rejects(() => limit(async () => { throw new Error("boom"); }), /boom/);
  const ok = await limit(async () => "recovered");
  assert.equal(ok, "recovered");
});

test("resolveMcpTarget matches project and task by #number, id, or title", () => {
  const projects = [
    {
      id: "proj-alpha",
      number: 1,
      title: "Alpha",
      tasks: [
        { id: "task-a", number: 10 },
        { id: "task-b", number: 11 },
      ],
    },
    {
      id: "proj-beta",
      number: 2,
      title: "Beta",
      tasks: [{ id: "task-c", number: 42 }],
    },
  ];

  assert.deepEqual(resolveMcpTarget({ task: "#42" }, projects), {
    projectId: "proj-beta",
    taskId: "task-c",
    needsOnly: false,
  });
  assert.deepEqual(resolveMcpTarget({ project: "#1", filter: "needs_you" }, projects), {
    projectId: "proj-alpha",
    taskId: null,
    needsOnly: true,
  });
  assert.deepEqual(resolveMcpTarget({ project: "alpha" }, projects), {
    projectId: "proj-alpha",
    taskId: null,
    needsOnly: false,
  });
  assert.deepEqual(resolveMcpTarget({ task: "task-b" }, projects), {
    projectId: "proj-alpha",
    taskId: "task-b",
    needsOnly: false,
  });
});

test("parseMcpTarget unwraps initialTarget or raw tool input", () => {
  assert.deepEqual(
    parseMcpTarget({ initialTarget: { project: "#2", task: null, filter: "needs_you" } }),
    { project: "#2", task: null, filter: "needs_you" },
  );
  assert.deepEqual(parseMcpTarget({ task: "#9" }), { project: null, task: "#9", filter: null });
  assert.equal(parseMcpTarget({}), null);
});
