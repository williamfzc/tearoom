/**
 * Unit checks for structured Ask resolution state (explicit ask_action and legacy skip fallback).
 * Run with: node --test app/ui/src/components/askState.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { isAskSkipRecord, resolveAskOutcome } from "./askState.ts";

const rec = (seq, author, content) => ({ seq, author, at: "2026-12-12T00:00:00Z", content });

test("explicit ask_action=skip identifies skip regardless of wording", () => {
  const skip = rec(2, "owner", { text: "Deferred", reply_to: 1, quiet: true, ask_action: "skip" });
  assert.equal(isAskSkipRecord(skip), true);
  assert.equal(resolveAskOutcome(1, [skip]), "skipped");
});

test("legacy Task skip record (quiet + no mentions + 'Skipped') remains compatible", () => {
  const legacySkip = rec(2, "owner", { text: "Skipped", reply_to: 1, quiet: true });
  assert.equal(isAskSkipRecord(legacySkip), true);
  assert.equal(resolveAskOutcome(1, [legacySkip]), "skipped");
});

test("ordinary owner reply with text 'Skipped' mentioning a bot is treated as an answer", () => {
  const answer = rec(2, "owner", { text: "Skipped", reply_to: 1, mentions: ["bot-1"] });
  assert.equal(isAskSkipRecord(answer), false);
  assert.equal(resolveAskOutcome(1, [answer]), "answered");
});

test("an explicit answer after a skip resolves to answered", () => {
  const records = [
    rec(2, "owner", { text: "Skipped", reply_to: 1, quiet: true, ask_action: "skip" }),
    rec(3, "owner", { text: "Go ahead", reply_to: 1, mentions: ["bot-1"] }),
  ];
  assert.equal(resolveAskOutcome(1, records), "answered");
});
