/**
 * Unit tests for LiveActivityStream trail normalization and rendering.
 *   node --test src/components/LiveActivityStream.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let LiveActivityStream;
let normalizeActivityTrail;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ LiveActivityStream, normalizeActivityTrail } = await server.ssrLoadModule("/src/components/LiveActivityStream.tsx"));
});

after(() => server.close());

const html = (props) => renderToStaticMarkup(React.createElement(LiveActivityStream, props));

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

test("renders full latest status directly with layered previous steps and no caret", () => {
  const markup = html({
    trail: ["Reading LiveActivityStream.tsx", "Updating motion.css"],
    detail: "Running frontend typecheck and build verification",
  });
  assert.equal(
    markup,
    '<div class="activity-stream" aria-live="polite">'
      + '<span class="activity-stream-prev" title="Reading LiveActivityStream.tsx">Reading LiveActivityStream.tsx</span>'
      + '<span class="activity-stream-prev" title="Updating motion.css">Updating motion.css</span>'
      + '<span class="activity-stream-current" title="Running frontend typecheck and build verification">Running frontend typecheck and build verification</span>'
      + "</div>",
  );
  assert.doesNotMatch(markup, /activity-caret/);
});

test("compact mode keeps two lines and omits output when only internal noise is present", () => {
  const compactMarkup = html({
    trail: ["Step 1", "Step 2", "Step 3"],
    compact: true,
  });
  assert.equal(
    compactMarkup,
    '<div class="activity-stream is-compact" aria-live="polite">'
      + '<span class="activity-stream-prev" title="Step 2">Step 2</span>'
      + '<span class="activity-stream-current" title="Step 3">Step 3</span>'
      + "</div>",
  );
  assert.doesNotMatch(compactMarkup, /activity-caret/);
  assert.equal(html({ trail: ["Background notification"], detail: "tearoom hook" }), "");
});
