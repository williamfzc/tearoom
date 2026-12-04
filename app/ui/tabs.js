// VS Code-style preview-tab strip: single-click reuses one italic preview tab; double-click or activity pins it.
import { element, needsYouReasons, stageDotClass } from "./ui.js";

const MAX_TABS = 10;

export function createTabStrip(host, { onSelect, onPin, onEmpty }) {
  const tabs = []; // [{ kind: "project"|"room"|"bot", id, pinned: boolean }]

  const keyOf = (r) => `${r.kind}:${r.id}`;

  function record(route, { pin = false } = {}) {
    if (!route || !["project", "room", "bot"].includes(route.kind)) return;
    const key = keyOf(route);
    const existing = tabs.find((t) => keyOf(t) === key);
    if (existing) {
      if (pin) existing.pinned = true;
      return;
    }
    if (!pin) {
      const previewIdx = tabs.findIndex((t) => !t.pinned);
      if (previewIdx >= 0) {
        tabs[previewIdx] = { kind: route.kind, id: route.id, pinned: false };
        return;
      }
    }
    tabs.push({ kind: route.kind, id: route.id, pinned: Boolean(pin) });
    if (tabs.length > MAX_TABS) tabs.shift();
  }

  function pin(route) {
    if (!route) return;
    const existing = tabs.find((t) => keyOf(t) === keyOf(route));
    if (existing) existing.pinned = true;
  }

  function close(target, currentRoute) {
    const key = keyOf(target);
    const idx = tabs.findIndex((t) => keyOf(t) === key);
    if (idx < 0) return;
    tabs.splice(idx, 1);
    if (currentRoute && keyOf(currentRoute) === key) {
      const next = tabs[idx] || tabs[idx - 1] || null;
      if (next) onSelect?.(next);
      else onEmpty?.();
    }
  }

  function resolveMeta(tab, snapshot) {
    if (tab.kind === "bot") {
      const b = (snapshot?.bots || []).find((x) => x.id === tab.id);
      return b ? { label: `@${b.name}`, dot: b.needsYouCount > 0 ? "status-dot needs-you" : "status-dot" } : null;
    }
    if (tab.kind === "project") {
      const p = (snapshot?.projects || []).find((x) => x.id === tab.id);
      return p ? { label: p.title, num: p.number, dot: needsYouReasons(p).length ? "status-dot needs-you" : "status-dot in-progress" } : null;
    }
    for (const p of snapshot?.projects || []) {
      const t = p.active.concat(p.history).find((x) => x.id === tab.id);
      if (t) return { label: t.title, num: t.number, dot: stageDotClass(t.progress, t.needsYou) };
    }
    return null;
  }

  function render(snapshot, currentRoute) {
    if (!host) return;
    for (let i = tabs.length - 1; i >= 0; i--) {
      if (!resolveMeta(tabs[i], snapshot)) tabs.splice(i, 1);
    }
    if (tabs.length <= 1) {
      host.hidden = true;
      host.replaceChildren();
      return;
    }
    host.hidden = false;
    const activeKey = currentRoute ? keyOf(currentRoute) : "";
    host.replaceChildren(...tabs.map((tab) => {
      const meta = resolveMeta(tab, snapshot);
      const item = element("div", "open-tab");
      const active = keyOf(tab) === activeKey;
      item.dataset.active = String(active);
      item.dataset.preview = String(!tab.pinned);

      const main = element("button", "open-tab-btn");
      main.type = "button";
      main.setAttribute("aria-current", active ? "page" : "false");
      main.title = `${meta.num ? `#${meta.num} ` : ""}${meta.label}${tab.pinned ? "" : " (preview · double-click to pin)"}`;
      main.append(element("span", meta.dot));
      if (meta.num) main.append(element("span", "rail-num", `#${meta.num}`));
      main.append(element("span", "open-tab-label", meta.label));
      main.addEventListener("click", () => onSelect?.(tab));
      main.addEventListener("dblclick", () => {
        tab.pinned = true;
        onPin?.(tab);
        render(snapshot, currentRoute);
      });

      const x = element("button", "open-tab-close", "×");
      x.type = "button";
      x.setAttribute("aria-label", `Close ${meta.label}`);
      x.addEventListener("click", (e) => {
        e.stopPropagation();
        close(tab, currentRoute);
        render(snapshot, currentRoute);
      });
      item.append(main, x);
      return item;
    }));
  }

  return { record, pin, close, render };
}
