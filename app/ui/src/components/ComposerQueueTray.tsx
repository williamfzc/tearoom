/**
 * Staged message queue tray docked directly above the shared Composer.
 * Surfaces pending messages for steering, editing, withdrawal, or resuming.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import type { FormEvent, KeyboardEvent } from "react";
import type { QueuedMessageDto, QueueScopeType } from "../ipc/types";
import { isQueueSteerKey } from "../state/sendMode";
import { Icon } from "./Icon";

export interface QueueDeliveryReceipt {
  followUpStatus?: "nudged" | "queued_for_pump" | "no_targets";
  followUpRejected?: number;
  deliveryStatus?: "interrupted_queued_for_pump" | "queued_for_pump" | "no_targets";
  interruptOutcomes?: Array<{ outcome: string }>;
}

/** Honest, user-facing summary of a steer or interrupt-and-send receipt. */
export function formatQueueDeliveryFeedback(receipt: unknown): string | null {
  if (!receipt || typeof receipt !== "object") return null;
  const r = receipt as QueueDeliveryReceipt;
  if (r.deliveryStatus === "interrupted_queued_for_pump") {
    const stillWorking = r.interruptOutcomes?.some((o) => o.outcome === "still_working");
    return stillWorking ? "Interrupt sent · queued to send when idle" : "Interrupted turn · queued to send";
  }
  if (r.followUpStatus === "nudged") return "Steered running bot (next safe boundary)";
  if (r.followUpStatus === "queued_for_pump" || r.deliveryStatus === "queued_for_pump") {
    return (r.followUpRejected ?? 0) > 0
      ? "Bot not accepting steer · queued for next turn"
      : "Queued for next inbox turn";
  }
  return null;
}

export interface ComposerQueueTrayProps {
  scope: QueueScopeType;
  scopeId: string;
  items: QueuedMessageDto[];
  pendingIds?: ReadonlySet<string>;
  hasComposerDraft?: () => boolean;
  onSendNow(item: QueuedMessageDto): Promise<unknown> | unknown;
  onSendAllNow?(): Promise<unknown> | unknown;
  onInterruptItem?(item: QueuedMessageDto): Promise<unknown> | unknown;
  onInterruptAndSend?(): Promise<unknown> | unknown;
  onEdit(item: QueuedMessageDto, nextText?: string): Promise<boolean | void> | boolean | void;
  onCancel(item: QueuedMessageDto): Promise<unknown> | unknown;
  onResume?(): Promise<unknown> | unknown;
}

/** Transient receipt banner state shared by ProjectThread and TaskInspector. */
export function useQueueDeliveryFeedback(durationMs = 4000) {
  const [feedback, setFeedback] = useState<string | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const clear = useCallback(() => {
    if (timerRef.current) { clearTimeout(timerRef.current); timerRef.current = null; }
    setFeedback(null);
  }, []);
  useEffect(() => () => { if (timerRef.current) clearTimeout(timerRef.current); }, []);
  const report = useCallback((receipt: unknown) => {
    const next = formatQueueDeliveryFeedback(receipt);
    if (!next) return;
    if (timerRef.current) clearTimeout(timerRef.current);
    setFeedback(next);
    timerRef.current = setTimeout(() => { timerRef.current = null; setFeedback(null); }, durationMs);
  }, [durationMs]);
  return { feedback, report, clear };
}

/** Flush queued messages via a single coalesced steer call when available, else FIFO sequentially. */
export async function steerQueuedMessages(
  items: readonly QueuedMessageDto[],
  sendNow: (item: QueuedMessageDto) => Promise<unknown> | unknown,
  steerAll?: () => Promise<unknown> | unknown,
): Promise<unknown> {
  if (!items.length) return undefined;
  if (steerAll) return steerAll();
  let last: unknown;
  for (const item of items) {
    last = await sendNow(item);
  }
  return last;
}

function itemPreviewText(item: QueuedMessageDto): string {
  const raw = typeof item.content?.text === "string" ? item.content.text.trim() : "";
  if (raw) return raw.replace(/\s+/g, " ");
  const count = Array.isArray(item.content?.attachments) ? item.content.attachments.length : 0;
  return count > 0 ? (count === 1 ? "Attachment" : `${count} attachments`) : "(Empty message)";
}

export function ComposerQueueTray({
  scope,
  scopeId,
  items,
  pendingIds,
  hasComposerDraft,
  onSendNow,
  onSendAllNow,
  onInterruptItem,
  onInterruptAndSend,
  onEdit,
  onCancel,
  onResume,
}: ComposerQueueTrayProps) {
  const [busyId, setBusyId] = useState<string | null>(null);
  const [flushing, setFlushing] = useState(false);
  const [resuming, setResuming] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editText, setEditText] = useState("");

  if (!items.length) return null;

  const anyPaused = items.some((item) => item.paused);

  const runItem = async (id: string, fn: () => Promise<unknown> | unknown) => {
    if (busyId === id) return;
    setBusyId(id);
    try {
      await fn();
    } finally {
      setBusyId((current) => (current === id ? null : current));
    }
  };

  const startEdit = (item: QueuedMessageDto) => {
    if (hasComposerDraft?.()) {
      setEditingId(item.id);
      setEditText(typeof item.content?.text === "string" ? item.content.text : "");
      return;
    }
    void runItem(item.id, () => onEdit(item));
  };

  const commitInlineEdit = async (event: FormEvent, item: QueuedMessageDto) => {
    event.preventDefault();
    const trimmed = editText.trim();
    const hasFiles = Array.isArray(item.content?.attachments) && item.content.attachments.length > 0;
    if (!trimmed && !hasFiles) return;
    await runItem(item.id, async () => {
      const ok = await onEdit(item, trimmed);
      if (ok !== false) setEditingId(null);
    });
  };

  const handleEditKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setEditingId(null);
    }
  };

  const handleResume = async () => {
    if (!onResume || resuming || flushing) return;
    setResuming(true);
    try {
      await onResume();
    } finally {
      setResuming(false);
    }
  };

  const handleSendAllNow = async () => {
    if (!onSendAllNow || flushing || busyId) return;
    setFlushing(true);
    try {
      await onSendAllNow();
    } finally {
      setFlushing(false);
    }
  };

  const handleInterruptAll = async () => {
    if (!onInterruptAndSend || flushing || busyId) return;
    setFlushing(true);
    try {
      await onInterruptAndSend();
    } finally {
      setFlushing(false);
    }
  };

  const handleTrayKey = (event: KeyboardEvent<HTMLElement>) => {
    if (editingId) return;
    const target = event.target as HTMLElement | null;
    if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)) return;
    if (!isQueueSteerKey(event, event.nativeEvent.isComposing)) return;
    if (hasComposerDraft?.() || !onSendAllNow) return;
    event.preventDefault();
    void handleSendAllNow();
  };

  return (
    <section
      className={`composer-queue-tray${anyPaused ? " is-paused" : ""}`}
      data-queue-scope={scope}
      data-queue-scope-id={scopeId}
      aria-label="Queued messages"
      onKeyDown={handleTrayKey}
    >
      <div className="composer-queue-head">
        <span className="composer-queue-title">Queued · {items.length}</span>
        {anyPaused && <span className="composer-queue-paused">Paused</span>}
        {anyPaused && onResume ? (
          <button type="button" className="composer-queue-resume" disabled={resuming || flushing} onClick={() => void handleResume()}>
            {resuming ? "Resuming…" : "Resume"}
          </button>
        ) : (onSendAllNow || onInterruptAndSend) ? (
          <div className="composer-queue-head-actions">
            {onSendAllNow && (
              <button type="button" className="composer-queue-head-btn" title="Steer queued messages at next safe boundary (⌘↵)" disabled={flushing || Boolean(busyId)} onClick={() => void handleSendAllNow()}>
                {items.length > 1 ? "Steer all (⌘↵)" : "Steer (⌘↵)"}
              </button>
            )}
            {onInterruptAndSend && (
              <button type="button" className="composer-queue-head-btn is-interrupt" title="Abort current turn (Esc) and send queued messages" disabled={flushing || Boolean(busyId)} onClick={() => void handleInterruptAll()}>
                Interrupt &amp; send
              </button>
            )}
          </div>
        ) : null}
      </div>
      <ol className="composer-queue-list">
        {items.map((item, index) => {
          const busy = flushing || busyId === item.id || Boolean(pendingIds?.has(item.id));
          const isEditing = editingId === item.id;
          const preview = itemPreviewText(item);
          const attachmentsCount = Array.isArray(item.content?.attachments) ? item.content.attachments.length : 0;
          const hasReply = typeof item.content?.reply_to === "number";
          return (
            <li
              key={item.id}
              className={`composer-queue-item${item.paused ? " is-paused" : ""}${isEditing ? " is-editing" : ""}`}
              data-queue-id={item.id}
            >
              <span className="composer-queue-index" aria-hidden="true">{index + 1}</span>
              {isEditing ? (
                <form className="composer-queue-inline-edit" onSubmit={(event) => void commitInlineEdit(event, item)}>
                  <input
                    className="composer-queue-input"
                    aria-label="Edit queued message"
                    value={editText}
                    autoFocus
                    disabled={busy}
                    onChange={(event) => setEditText(event.currentTarget.value)}
                    onKeyDown={handleEditKey}
                  />
                  <button
                    type="submit"
                    className="composer-queue-inline-btn"
                    disabled={busy || (!editText.trim() && attachmentsCount === 0)}
                  >
                    Save
                  </button>
                  <button
                    type="button"
                    className="composer-queue-inline-btn"
                    disabled={busy}
                    onClick={() => setEditingId(null)}
                  >
                    Cancel
                  </button>
                </form>
              ) : (
                <>
                  <div className="composer-queue-body">
                    <span className="composer-queue-text" title={preview}>{preview}</span>
                    {pendingIds?.has(item.id) && <span className="composer-queue-badge">Saving…</span>}
                    {attachmentsCount > 0 && (
                      <span className="composer-queue-badge">
                        {attachmentsCount === 1 ? "1 file" : `${attachmentsCount} files`}
                      </span>
                    )}
                    {hasReply && <span className="composer-queue-badge">Reply</span>}
                  </div>
                  <div className="composer-queue-actions">
                    <button type="button" className="composer-queue-btn" aria-label="Steer now" title="Steer at next safe boundary (⌘↵)" disabled={busy} onClick={() => void runItem(item.id, () => onSendNow(item))}><Icon name="send" size={13} /></button>
                    {onInterruptItem && (
                      <button type="button" className="composer-queue-btn" aria-label="Interrupt and send" title="Interrupt turn (Esc) and send" disabled={busy} onClick={() => void runItem(item.id, () => onInterruptItem(item))}><Icon name="stop" size={13} /></button>
                    )}
                    <button type="button" className="composer-queue-btn" aria-label="Edit queued message" title="Edit" disabled={busy} onClick={() => startEdit(item)}><Icon name="edit" size={13} /></button>
                    <button type="button" className="composer-queue-btn" aria-label="Remove queued message" title="Remove" disabled={busy} onClick={() => void runItem(item.id, () => onCancel(item))}><Icon name="close" size={13} /></button>
                  </div>
                </>
              )}
            </li>
          );
        })}
      </ol>
    </section>
  );
}
