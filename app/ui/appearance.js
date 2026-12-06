// Desktop appearance preference and the resolved theme for the UI and terminal.
const key = "tearoom.appearance";
const system = window.matchMedia("(prefers-color-scheme: light)");
const changes = new EventTarget();
let preference = "system";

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
  changes.dispatchEvent(new Event("change"));
}

export function setAppearance(preferred) {
  preference = preferred;
  applyAppearance();
  try {
    localStorage.setItem(key, preferred);
    return true;
  } catch { return false; }
}

export function onAppearanceChange(listener) {
  changes.addEventListener("change", listener);
}

system.addEventListener("change", applyAppearance);
applyAppearance();
