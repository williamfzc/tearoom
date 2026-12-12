/**
 * Unit checks for structured Ask resolution state (explicit ask_action and legacy skip fallback).
 * Run with: node --test app/ui/src/components/askState.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  askReplyTarget,
  isAskSkipRecord,
  resolveActiveAskIndex,
  resolveActiveOpenAsk,
  resolveAskOutcome,
  resolveEffectiveReplyTarget,
} from "./askState.ts";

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

const asks = [
  { seq: 42, author: "bot-1", text: "Ship to staging first?\nMore details" },
  { seq: 50, author: "bot-2", text: "", questions: [{ question: "Keep legacy flag?" }] },
  { seq: 70, author: "bot-1", text: "" },
];
const botNames = new Map([["bot-1", "pi"], ["bot-2", "codex"]]);

test("resolveActiveOpenAsk tracks activeSeq, fallbackIndex, and Task latest-ask default", () => {
  assert.equal(resolveActiveOpenAsk([]), null);
  assert.equal(resolveActiveAskIndex([], null, 0), -1);
  // Single ask
  assert.equal(resolveActiveOpenAsk([asks[0]])?.seq, 42);
  // Direct Chat default (first) and switching activeSeq
  assert.equal(resolveActiveOpenAsk(asks)?.seq, 42);
  assert.equal(resolveActiveOpenAsk(asks, { activeSeq: 50, fallbackIndex: 0 })?.seq, 50);
  // Closing active e50 advances via fallbackIndex 1 to e70, then clamps to e42
  assert.equal(resolveActiveOpenAsk([asks[0], asks[2]], { activeSeq: 50, fallbackIndex: 1 })?.seq, 70);
  assert.equal(resolveActiveOpenAsk([asks[0]], { activeSeq: 70, fallbackIndex: 1 })?.seq, 42);
  // Task default picks latest open ask
  assert.equal(resolveActiveOpenAsk(asks, { defaultSide: "last" })?.seq, 70);
  assert.equal(resolveActiveOpenAsk([asks[0], asks[1]], { defaultSide: "last" })?.seq, 50);
});

test("askReplyTarget resolves author name and excerpt from ask text, questions, or record fallback", () => {
  assert.deepEqual(askReplyTarget(asks[0], botNames), {
    seq: 42,
    author: "bot-1",
    name: "pi",
    excerpt: "Ship to staging first?",
  });
  assert.deepEqual(askReplyTarget(asks[1], botNames), {
    seq: 50,
    author: "bot-2",
    name: "codex",
    excerpt: "Keep legacy flag?",
  });
  assert.deepEqual(
    askReplyTarget(asks[2], botNames, rec(70, "bot-1", { text: "Fallback from record" })),
    { seq: 70, author: "bot-1", name: "pi", excerpt: "Fallback from record" },
  );
});

test("resolveEffectiveReplyTarget enforces precedence: manual reply > active open ask (unless dismissed) > null", () => {
  const ask42 = askReplyTarget(asks[0], botNames);
  const ask50 = askReplyTarget(asks[1], botNames);
  const manual10 = { seq: 10, author: "bot-1", name: "pi", excerpt: "Earlier note" };

  // 1. Single open ask auto-binds by default
  assert.deepEqual(
    resolveEffectiveReplyTarget({ manualReply: null, defaultAskReply: ask42, dismissedAskSeq: null }),
    { target: ask42, source: "ask" },
  );

  // 2. Dismissing e42 suppresses only e42
  assert.equal(
    resolveEffectiveReplyTarget({ manualReply: null, defaultAskReply: ask42, dismissedAskSeq: 42 }),
    null,
  );

  // 3. Switching activeSeq to e50 (or a new ask arriving) re-enables auto-binding
  assert.deepEqual(
    resolveEffectiveReplyTarget({ manualReply: null, defaultAskReply: ask50, dismissedAskSeq: 42 }),
    { target: ask50, source: "ask" },
  );

  // 4. Ask closed (defaultAskReply = null) clears target
  assert.equal(
    resolveEffectiveReplyTarget({ manualReply: null, defaultAskReply: null, dismissedAskSeq: null }),
    null,
  );

  // 5. Explicit manual reply overrides active open ask
  assert.deepEqual(
    resolveEffectiveReplyTarget({ manualReply: manual10, defaultAskReply: ask42, dismissedAskSeq: null }),
    { target: manual10, source: "manual" },
  );

  // 6. Explicit manual reply to a previously dismissed ask still binds as manual
  assert.deepEqual(
    resolveEffectiveReplyTarget({ manualReply: ask42, defaultAskReply: ask42, dismissedAskSeq: 42 }),
    { target: ask42, source: "manual" },
  );
});
