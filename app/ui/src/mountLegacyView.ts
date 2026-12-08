// Transitional Outside UI boundary for React roots hosted by the workspace coordinator.
// The coordinator inserts these hosts synchronously. React releases effects on removal.
import type { ReactNode } from "react";
import { flushSync } from "react-dom";
import { createRoot, type Root } from "react-dom/client";

const mounted = new Map<HTMLElement, { root: Root; lifetime: HTMLElement }>();
const observer = new MutationObserver((changes) => {
  if (!changes.some((change) => change.removedNodes.length)) return;
  for (const [host, { lifetime, root }] of mounted) {
    if (lifetime.isConnected) continue;
    mounted.delete(host);
    root.unmount();
  }
  if (!mounted.size) observer.disconnect();
});

export function mountLegacyView(host: HTMLElement, content: ReactNode, lifetime = host): void {
  if (!mounted.size) {
    observer.observe(document.getElementById("root") ?? document.body, { childList: true, subtree: true });
  }
  const root = mounted.get(host)?.root ?? createRoot(host);
  mounted.set(host, { root, lifetime });
  flushSync(() => root.render(content));
}
