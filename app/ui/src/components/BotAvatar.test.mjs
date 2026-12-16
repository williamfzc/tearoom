// Deterministic matte-pebble Bot avatar contract: stable identity, needs-you amber override, and safe fallback.
import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

test("botAvatarSpec is deterministic, case-insensitive, and overrides palette on needs state", async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
  try {
    const { botAvatarSpec, taskActorNames, BotAvatarStack } = await server.ssrLoadModule("/src/components/BotAvatar.tsx");
    const a = botAvatarSpec("claude");
    const b = botAvatarSpec("  Claude  ");
    assert.deepEqual(a, b);

    const needs = botAvatarSpec("claude", "needs");
    assert.notEqual(needs.palette.mid, a.palette.mid);
    assert.equal(needs.faceIndex, a.faceIndex);
    assert.equal(needs.tilt, a.tilt);
    assert.equal(needs.phase, a.phase);

    const names = ["claude", "codex", "architect", "reviewer", "qa", "ops"];
    const uniqueFaces = new Set(names.map((n) => `${botAvatarSpec(n).faceIndex}:${botAvatarSpec(n).palette.mid}`));
    assert.ok(uniqueFaces.size >= 4, "distinct bot names should map to distinct pebble avatars");

    const fallback = botAvatarSpec("");
    assert.equal(fallback.faceIndex >= 0 && fallback.faceIndex < 8, true);
    assert.match(fallback.phase, /^-\d+\.\d{2}s$/);

    // taskActorNames prioritizes openAsk author on needs, resolves bot IDs, and falls back to latestActivity.agent.
    const bots = [{ id: "b1", name: "claude" }, { id: "b2", name: "reviewer" }];
    assert.deepEqual(
      taskActorNames({ assignees: ["b1"], openAsks: [{ author: "b2" }] }, bots, "needs"),
      ["reviewer", "claude"],
    );
    assert.deepEqual(
      taskActorNames({ assignees: [], latestActivity: { agent: "codex" } }, bots, "working"),
      ["codex"],
    );

    // BotAvatarStack renders orbit ring for working, ×N only when workerCount > 1, and +N overflow.
    const workingHtml = renderToStaticMarkup(React.createElement(BotAvatarStack, {
      names: ["claude", "codex", "reviewer"], size: 18, max: 2, state: "working", workerCount: 3,
    }));
    assert.match(workingHtml, /bot-orbit-g/);
    assert.match(workingHtml, /\+1/);
    assert.match(workingHtml, /×3/);

    const singleWorkerHtml = renderToStaticMarkup(React.createElement(BotAvatarStack, {
      names: ["claude"], size: 18, state: "working", workerCount: 1,
    }));
    assert.doesNotMatch(singleWorkerHtml, /worker-count-chip/);
  } finally {
    await server.close();
  }
});
