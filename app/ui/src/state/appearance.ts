// Desktop appearance preference and resolved palette.
// Applies system changes and persists explicit theme choices in the local WebView.
import { useSyncExternalStore } from "react";

const key = "tearoom.appearance";
const system = window.matchMedia("(prefers-color-scheme: light)");
export type Appearance = "system" | "light" | "dark";
let preference: Appearance = "system";
const listeners = new Set<() => void>();

try {
  const saved = localStorage.getItem(key);
  if (saved === "light" || saved === "dark") preference = saved;
} catch { /* Storage can be unavailable in a temporary WebView. */ }

export function appearancePreference() { return preference; }

export function resolvedAppearance() {
  return preference === "system" ? (system.matches ? "light" : "dark") : preference;
}

function applyAppearance() {
  const resolved = resolvedAppearance();
  if (document.documentElement.dataset.appearance === resolved) return;
  document.documentElement.dataset.appearance = resolved;
  for (const listener of listeners) listener();
}

export function setAppearance(preferred: Appearance) {
  preference = preferred;
  applyAppearance();
  try {
    localStorage.setItem(key, preferred);
    return true;
  } catch { return false; }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function useResolvedAppearance() {
  return useSyncExternalStore(subscribe, resolvedAppearance);
}

system.addEventListener("change", applyAppearance);
applyAppearance();
