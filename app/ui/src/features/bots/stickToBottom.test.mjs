/**
 * Unit checks for the Direct Chat stick-to-bottom rules.
 * Run with: node --test app/ui/src/features/bots/stickToBottom.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { STICK_THRESHOLD_PX, nextStickState } from "./stickToBottom.ts";

// 1000px of Records in a 400px viewport: the bottom is scrollTop 600.
const view = (scrollTop, { scrollHeight = 1000, clientHeight = 400 } = {}) => ({ scrollTop, scrollHeight, clientHeight });
const bottom = 600;

test("pins when the transcript reaches the bottom", () => {
  assert.equal(nextStickState(false, 400, view(bottom)), true);
});

test("pins within the threshold", () => {
  assert.equal(nextStickState(false, bottom - 100, view(bottom - STICK_THRESHOLD_PX)), true);
});

test("stays unpinned beyond the threshold while moving down", () => {
  assert.equal(nextStickState(false, bottom - 120, view(bottom - STICK_THRESHOLD_PX - 1)), false);
});

test("unpins when the user scrolls up beyond the threshold", () => {
  assert.equal(nextStickState(true, bottom, view(bottom - 120)), false);
});

test("keeps the pin while a programmatic scroll moves down", () => {
  assert.equal(nextStickState(true, 100, view(300)), true);
});

test("content shorter than the viewport counts as the bottom", () => {
  assert.equal(nextStickState(false, 0, view(0, { scrollHeight: 300, clientHeight: 400 })), true);
});

test("bottom overscroll stays pinned", () => {
  assert.equal(nextStickState(true, bottom, view(bottom + 24)), true);
});

test("honours a custom threshold", () => {
  assert.equal(nextStickState(false, bottom - 200, view(bottom - 150), 160), true);
  assert.equal(nextStickState(false, bottom - 200, view(bottom - 150), 140), false);
});
