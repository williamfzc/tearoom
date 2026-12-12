// Spinner icons share the document animation timeline, including after motion preferences change.
import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

test("spinner animations start at the shared timeline origin", async () => {
  const server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
  try {
    const { Icon } = await server.ssrLoadModule("/src/components/Icon.tsx");
    const icon = Icon({ name: "spinner", className: "spin-icon" });
    const animation = { startTime: 123 };
    const node = { getAnimations: () => [animation] };
    icon.props.ref(node);
    assert.equal(animation.startTime, 0);
    animation.startTime = 456;
    icon.props.onAnimationStart({ currentTarget: node });
    assert.equal(animation.startTime, 0);
    icon.props.ref(null);
  } finally {
    await server.close();
  }
});
