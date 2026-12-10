/**
 * Unit checks for the Task progress projection.
 * Run with: node --test app/ui/src/state/taskProgress.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { taskProgress } from "./taskProgress.ts";

const counts = (partial) => ({ active: 0, settled: 0, pending: 0, launching: 0, running: 0, ...partial });
const task = (status, workers, botThreads) => ({ status, workers, botThreads });

test("running Workers advance and name their count", () => {
  const progress = taskProgress(task("in_progress", counts({ active: 2, running: 2 })));
  assert.equal(progress.advancing, true);
  assert.equal(progress.phase, "running");
  assert.equal(progress.tone, "working");
  assert.equal(progress.label, "2 workers running");
});

test("queued Workers ride along with the running count", () => {
  const progress = taskProgress(task("in_progress", counts({ active: 3, running: 1, pending: 2 })));
  assert.equal(progress.label, "1 worker running · 2 queued");
});

test("launching Workers read as waking, not running", () => {
  const progress = taskProgress(task("in_progress", counts({ active: 1, launching: 1 })));
  assert.equal(progress.advancing, true);
  assert.equal(progress.phase, "launching");
  assert.equal(progress.tone, "waking");
  assert.equal(progress.label, "1 worker launching");
});

test("pending-only Workers read as queued", () => {
  const progress = taskProgress(task("in_progress", counts({ active: 3, pending: 3 })));
  assert.equal(progress.phase, "queued");
  assert.equal(progress.tone, "waking");
  assert.equal(progress.label, "3 workers queued");
});

test("a working Task side-thread Bot advances a Task with no Workers", () => {
  const progress = taskProgress(task("in_progress", counts({}), { working: 1 }));
  assert.equal(progress.advancing, true);
  assert.equal(progress.phase, "bot");
  assert.equal(progress.tone, "working");
  assert.equal(progress.label, "1 bot working");
});

test("in_progress with no Worker and no working Bot is idle", () => {
  const progress = taskProgress(task("in_progress", counts({})));
  assert.equal(progress.advancing, false);
  assert.equal(progress.phase, "idle");
  assert.equal(progress.tone, "idle");
});

test("waiting is not advancing even when the panel has no Workers", () => {
  const progress = taskProgress(task("waiting", counts({})));
  assert.equal(progress.advancing, false);
  assert.equal(progress.phase, "waiting");
  assert.equal(progress.tone, "idle");
});

test("closed Tasks settle into their own phases", () => {
  assert.equal(taskProgress(task("delivered", counts({ settled: 2 }))).phase, "delivered");
  assert.equal(taskProgress(task("canceled", counts({ settled: 1 }))).phase, "canceled");
  assert.equal(taskProgress(task("todo", counts({}))).phase, "todo");
});

test("older snapshots without phase tallies count active as running", () => {
  const progress = taskProgress(task("in_progress", { active: 2, settled: 0 }));
  assert.equal(progress.phase, "running");
  assert.equal(progress.running, 2);
  assert.equal(progress.label, "2 workers running");
});

test("an explicit Bot session count overrides the projection", () => {
  const progress = taskProgress(task("in_progress", counts({}), { working: 0 }), 2);
  assert.equal(progress.phase, "bot");
  assert.equal(progress.label, "2 bots working");
});
