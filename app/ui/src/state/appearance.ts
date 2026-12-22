// Desktop appearance state synced with `$TEAROOM_HOME/theme.toml`.
// Applies dark/light appearance, custom token overrides, and system appearance changes.
import { useSyncExternalStore } from "react";
import { transport } from "../ipc/transport";
import type { ThemeConfig, ThemeName } from "../ipc/types";

export type Appearance = "system" | "light" | "dark";
export type { ThemeName };

const OVERRIDE_CSS_VARS: Record<string, string> = {
  bg: "--bg",
  rail_bg: "--rail-bg",
  surface: "--surface",
  sheet_bg: "--sheet-bg",
  surface_subtle: "--surface-subtle",
  hover: "--hover",
  active_tint: "--active-tint",
  border: "--border",
  border_strong: "--border-strong",
  ink: "--ink",
  muted: "--muted",
  faint: "--faint",
  btn_primary_bg: "--btn-primary-bg",
  btn_primary_hover: "--btn-primary-hover",
  btn_primary_ink: "--btn-primary-ink",
  accent: "--accent",
  accent_soft: "--accent-soft",
  warn: "--warn",
  warn_bg: "--warn-bg",
  ok: "--ok",
  danger: "--danger",
  danger_bg: "--danger-bg",
};

const system = window.matchMedia("(prefers-color-scheme: light)");
const listeners = new Set<() => void>();
let current: ThemeConfig = { appearance: "system", theme: "celadon" };
let confirmed: ThemeConfig = current;
let pendingSaves = 0;
let themeEpoch = 0;

export function themeSyncEpoch() {
  return themeEpoch;
}

function emit() {
  for (const listener of listeners) listener();
}

export function themeConfig(): ThemeConfig {
  return current;
}

function isMcpHost() {
  return typeof document !== "undefined" && document.documentElement.dataset.runtime === "mcp";
}

export function resolvedAppearance(): "light" | "dark" {
  if (isMcpHost()) {
    return document.documentElement.dataset.appearance === "light" ? "light" : "dark";
  }
  return current.appearance === "system" ? (system.matches ? "light" : "dark") : current.appearance;
}

function applyTheme() {
  if (isMcpHost()) {
    emit();
    return;
  }
  const root = document.documentElement;
  const resolved = resolvedAppearance();
  root.dataset.appearance = resolved;
  root.dataset.theme = current.theme;
  for (const cssVar of Object.values(OVERRIDE_CSS_VARS)) {
    root.style.removeProperty(cssVar);
  }
  const overrides = resolved === "light" ? current.light : current.dark;
  if (overrides) {
    for (const [key, value] of Object.entries(overrides)) {
      const cssVar = OVERRIDE_CSS_VARS[key];
      if (cssVar && value) root.style.setProperty(cssVar, value);
    }
  }
  emit();
}

export function syncThemeConfig(incoming?: ThemeConfig, expectedEpoch?: number) {
  if (isMcpHost() || !incoming || pendingSaves > 0 || (expectedEpoch !== undefined && expectedEpoch !== themeEpoch)) return;
  confirmed = incoming;
  current = incoming;
  applyTheme();
}

export async function saveThemeConfig(patch: { appearance?: Appearance; theme?: ThemeName }): Promise<{ ok: boolean; error?: string }> {
  themeEpoch += 1;
  const next: ThemeConfig = {
    ...current,
    appearance: patch.appearance ?? current.appearance,
    theme: patch.theme ?? current.theme,
  };
  current = next;
  applyTheme();
  pendingSaves += 1;
  try {
    const saved = await transport.themeUpdate({
      appearance: patch.appearance,
      theme: patch.theme,
    });
    confirmed = saved;
    if (pendingSaves === 1) {
      current = saved;
      applyTheme();
    }
    return { ok: true };
  } catch (error) {
    if (pendingSaves === 1) {
      current = confirmed;
      applyTheme();
    }
    return { ok: false, error: error instanceof Error ? error.message : String(error) };
  } finally {
    pendingSaves = Math.max(0, pendingSaves - 1);
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function useThemeConfig() {
  return useSyncExternalStore(subscribe, themeConfig);
}

export function useResolvedAppearance() {
  return useSyncExternalStore(subscribe, resolvedAppearance, resolvedAppearance);
}

system.addEventListener("change", applyTheme);
applyTheme();
