/**
 * Unit tests for LiveActivityStream trail normalization and rendering.
 *   node --test src/components/LiveActivityStream.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

let server;
let normalizeActivityTrail;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ normalizeActivityTrail } = await server.ssrLoadModule("/src/components/LiveActivityStream.tsx"));
});

after(() => server.close());

test("deduplicates adjacent entries, appends fallback detail, and caps line count", () => {
  assert.deepEqual(
    normalizeActivityTrail(["Reading files", "Reading files", "Running cargo test", "Formatting"], "Formatting", 3),
    ["Reading files", "Running cargo test", "Formatting"],
  );
  assert.deepEqual(
    normalizeActivityTrail(["Step 1", "Step 2", "Step 3", "Step 4"], null, 2),
    ["Step 3", "Step 4"],
  );
  assert.deepEqual(normalizeActivityTrail(null, "  Editing UI  ", 3), ["Editing UI"]);
  assert.deepEqual(normalizeActivityTrail(["Background notification", "Reading App.tsx"], "Handling background notification", 3), ["Reading App.tsx"]);
  assert.deepEqual(normalizeActivityTrail([], "   ", 3), []);
});
