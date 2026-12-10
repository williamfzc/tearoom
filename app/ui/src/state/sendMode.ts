// Composer send preference: which key queues and which one follows up while a Bot works.
// Persists the working-Bot shortcut in the local WebView; the Composer reads it per keystroke.
import { useSyncExternalStore } from "react";

const key = "tearoom.sendMode";
export type SendMode = "enter_queue" | "enter_followup";
let preference: SendMode = "enter_queue";
const listeners = new Set<() => void>();

try {
  if (localStorage.getItem(key) === "enter_followup") preference = "enter_followup";
} catch { /* Storage can be unavailable in a temporary WebView. */ }

export function sendModePreference() { return preference; }

export function setSendMode(preferred: SendMode) {
  preference = preferred;
  for (const listener of listeners) listener();
  try {
    localStorage.setItem(key, preferred);
    return true;
  } catch { return false; }
}

/** Whether this Enter press asks for a mid-turn follow-up instead of the queue. */
export function followUpForKey(mode: SendMode, event: { metaKey: boolean; ctrlKey: boolean }) {
  const modified = event.metaKey || event.ctrlKey;
  return mode === "enter_queue" ? modified : !modified;
}

/** The modifier-key half of the working-Bot shortcut hint. */
export function modifierHint(mode: SendMode) {
  return mode === "enter_queue" ? "⌘/Ctrl+Enter follows up" : "⌘/Ctrl+Enter queues";
}

export function shortcutHint(mode: SendMode) {
  return `Enter ${mode === "enter_queue" ? "queues" : "follows up"} · ${modifierHint(mode)}`;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function useSendMode() {
  return useSyncExternalStore(subscribe, sendModePreference);
}
