// Composer send preference, Enter submit gating, and optimistic send reconciliation.
// Persists the working-Bot shortcut in the local WebView; shared by Composer, ProjectThread, and TaskInspector.
import { useSyncExternalStore } from "react";
import type { RecordDto } from "../ipc/types";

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

export interface ComposerEnterInput {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  isComposing?: boolean;
  keyCode?: number;
}

export interface MentionListLike {
  isConnected: boolean;
  childElementCount: number;
}

export type ComposerEnterAction = "passthrough" | "block" | "submit";

export interface PendingMessage {
  key: string;
  text: string;
  baselineSeq: number;
  settledSeq?: number;
}

/** Syncs the Composer's composition ref with ProseMirror's authoritative view.composing and keydown flags. */
export function syncComposerComposing(
  composing: { current: boolean },
  event: Pick<ComposerEnterInput, "isComposing" | "keyCode">,
  viewComposing = false,
) {
  const active = Boolean(viewComposing || event.isComposing || event.keyCode === 229);
  if (!active && composing.current) composing.current = false;
  return active;
}

/** Syncs the mention-open ref against the live listbox DOM so a detached or empty list never swallows Enter. */
export function syncSuggestionOpen(suggestionOpen: { current: boolean }, list: MentionListLike | null) {
  const open = Boolean(suggestionOpen.current && list?.isConnected && list.childElementCount > 0);
  if (!open && suggestionOpen.current) suggestionOpen.current = false;
  return open;
}

/** Decides whether a keydown should pass through to TipTap/IME/mention, block default newline, or submit. */
export function resolveComposerEnter(
  event: ComposerEnterInput,
  state: {
    composing: { current: boolean };
    viewComposing?: boolean;
    suggestionOpen: { current: boolean };
    mentionList: MentionListLike | null;
    submitBlocked?: boolean;
    recentCompositionEnd?: boolean;
  },
): ComposerEnterAction {
  const composing = syncComposerComposing(state.composing, event, state.viewComposing);
  const suggestionOpen = syncSuggestionOpen(state.suggestionOpen, state.mentionList);
  if (!isComposerSubmitKey(event, composing, suggestionOpen)) return "passthrough";
  if (state.submitBlocked || state.recentCompositionEnd) return "block";
  return "submit";
}

function recordBodyText(content: RecordDto["content"]): string {
  return typeof content === "string" ? content : content.text || "";
}

/** Filters out optimistic sends already represented in records, matching exact seq first and unsettled owner text 1-to-1. */
export function reconcilePendingMessages<T extends PendingMessage>(
  pending: readonly T[],
  records: readonly Pick<RecordDto, "seq" | "author" | "content">[],
): T[] {
  if (!pending.length) return [];
  const recordMap = new Map(records.map((record) => [record.seq, record]));
  const consumed = new Set<number>();
  const matchedKeys = new Set<string>();
  for (const item of pending) {
    if (item.settledSeq != null && recordMap.has(item.settledSeq)) {
      matchedKeys.add(item.key);
      consumed.add(item.settledSeq);
    }
  }
  for (const item of pending) {
    if (matchedKeys.has(item.key) || item.settledSeq != null) continue;
    const expected = item.text.trim();
    const match = records.find((record) =>
      record.author === "owner"
      && record.seq > item.baselineSeq
      && !consumed.has(record.seq)
      && recordBodyText(record.content).trim() === expected,
    );
    if (match) {
      matchedKeys.add(item.key);
      consumed.add(match.seq);
    }
  }
  return pending.filter((item) => !matchedKeys.has(item.key));
}

/** Compares mention sets without treating a new Set as a changed recipient list. */
export function sameMentionNames(left: Set<string>, right: Set<string>) {
  return left.size === right.size && [...left].every((name) => right.has(name));
}

/** Claims the synchronous send lock only when all uploads have finished. */
export function beginComposerSubmit(lock: { current: boolean }, waiting: number) {
  if (lock.current || waiting > 0) return false;
  lock.current = true;
  return true;
}

/** Whether a keydown event is an Enter press eligible to submit or steer from the Composer. */
export function isComposerSubmitKey(event: ComposerEnterInput, composing = false, suggestionOpen = false) {
  if (composing || event.isComposing || event.keyCode === 229 || suggestionOpen) return false;
  return event.key === "Enter" && !event.shiftKey && !event.altKey;
}

/** Whether a keydown event is Cmd+Enter (macOS) or Ctrl+Enter (non-macOS) to steer queued messages. */
export function isQueueSteerKey(event: ComposerEnterInput, composing = false, suggestionOpen = false) {
  return isComposerSubmitKey(event, composing, suggestionOpen) && (event.metaKey || event.ctrlKey);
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
  return useSyncExternalStore(subscribe, sendModePreference, sendModePreference);
}
