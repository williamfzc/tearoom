/**
 * Unit checks for the composer's send-expectation hints.
 * Run with: node --test app/ui/src/state/liveState.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { botLiveState, botSessionStoppable, deliveryHint } from "./liveState.ts";

const target = (name, working = false) => ({ name, working });

test("chat stays silent while the Bot is idle", () => {
  assert.equal(deliveryHint([target("agy")], "chat"), "");
});

test("chat states that a send queues while the Bot works", () => {
  assert.equal(deliveryHint([target("agy", true)], "chat"), "Enter to queue · ⌘↵ follow-up");
});

test("a comment wakes idle recipients", () => {
  assert.equal(deliveryHint([target("agy"), target("bob")], "comment"), "Wakes @agy, @bob");
});

test("a comment queues for working recipients", () => {
  assert.equal(deliveryHint([target("agy", true)], "comment"), "Queues for @agy · ⌘↵ follow-up");
});

test("a comment splits woken and queued recipients", () => {
  assert.equal(deliveryHint([target("agy"), target("bob", true)], "comment"), "Wakes @agy · queues for @bob");
});

test("no recipients yields no hint", () => {
  assert.equal(deliveryHint([], "chat"), "");
  assert.equal(deliveryHint([], "comment"), "");
});

test("enter_followup mode flips the working hint wording", () => {
  assert.equal(deliveryHint([target("agy", true)], "chat", "enter_followup"), "Enter to follow up · ⌘↵ queue");
  assert.equal(deliveryHint([target("agy", true)], "comment", "enter_followup"), "Follows up @agy · ⌘↵ queue");
  assert.equal(deliveryHint([target("agy"), target("bob", true)], "comment", "enter_followup"), "Wakes @agy · follows up @bob");
});

test("unread work presents as working without a separate waking label", () => {
  assert.deepEqual(botLiveState({ unread: 1 }), { tone: "working", label: "Working", detail: "", live: true });
});

test("only the current session's working or blocked terminal can be stopped", () => {
  for (const status of ["working", "blocked", { state: "working" }, { status: "blocked" }]) {
    assert.equal(botSessionStoppable({ status }), true, JSON.stringify(status));
  }
  for (const session of [null, {}, { status: "idle" }, { status: "done" }, { status: "error" }, { unread: 3 }, { status: "idle", attention: "Needs input" }]) {
    assert.equal(botSessionStoppable(session), false, JSON.stringify(session));
  }
  assert.equal(botSessionStoppable({ status: "working", attention: "Needs input" }), true);
});
