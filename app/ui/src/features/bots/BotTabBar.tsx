/**
 * Compact session tab bar for Bot Direct Chat.
 * Renders the Bot's permanent Main tab, isolated Side session tabs,
 * a `+` trigger to open new side sessions, and a clear session-reset action.
 */
import { useState, type KeyboardEvent } from "react";
import { Icon } from "../../components/Icon";
import { transport } from "../../ipc/transport";
import type { BotSummary, BotThreadSummary } from "../../ipc/types";
import { botLiveState } from "../../state/liveState";

interface Props {
  bot: BotSummary;
  activeThreadId: string;
  activeRecordCount: number;
  busy?: boolean;
  onSelect: (threadId: string) => void;
  onNewSession: () => void;
  onRefresh?: () => Promise<unknown> | unknown;
  onError?: (error: unknown) => void;
}

function defaultThreads(bot: BotSummary): BotThreadSummary[] {
  if (bot.threads?.length) return bot.threads;
  return [{
    id: bot.directProjectId,
    title: "Main",
    kind: "main",
    live: false,
    status: bot.status,
    activity: bot.activity,
    unread: bot.unread,
    attention: bot.attention,
    openAskCount: bot.openAskCount,
  }];
}

export function BotTabBar({ bot, activeThreadId, activeRecordCount, busy, onSelect, onNewSession, onRefresh, onError }: Props) {
  const [creating, setCreating] = useState(false);
  const [closingId, setClosingId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState("");
  const threads = defaultThreads(bot);
  const activeThread = threads.find((t) => t.id === activeThreadId) ?? threads[0];
  const isMain = !activeThread || activeThread.kind === "main";

  const createSide = async () => {
    if (creating) return;
    setCreating(true);
    onError?.(null);
    try {
      const created = await transport.botThreadCreate({ bot: bot.id });
      onSelect(created.id);
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    } finally {
      setCreating(false);
    }
  };

  const closeSide = async (thread: BotThreadSummary) => {
    if (closingId) return;
    const count = thread.id === activeThreadId ? Math.max(thread.recordCount ?? 0, activeRecordCount) : (thread.recordCount ?? 0);
    const hasActivity = thread.live || count > 0 || thread.unread > 0 || thread.openAskCount > 0;
    if (hasActivity && !window.confirm(`Close side session “${thread.title}”? Its transcript will be deleted.`)) {
      return;
    }
    setClosingId(thread.id);
    onError?.(null);
    try {
      await transport.botThreadClose({ project: thread.id, confirm: true });
      if (activeThreadId === thread.id) onSelect(bot.directProjectId);
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    } finally {
      setClosingId(null);
    }
  };

  const commitRename = async (thread: BotThreadSummary) => {
    const next = draftTitle.trim();
    setEditingId(null);
    if (!next || next === thread.title) return;
    onError?.(null);
    try {
      await transport.projectUpdate({ project: thread.id, title: next });
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    }
  };

  const onRenameKey = (event: KeyboardEvent<HTMLInputElement>, thread: BotThreadSummary) => {
    if (event.key === "Enter") { event.preventDefault(); void commitRename(thread); }
    else if (event.key === "Escape") { event.preventDefault(); setEditingId(null); }
  };

  return (
    <div className="bot-tab-bar">
      <div className="bot-tab-strip" role="tablist" aria-label="Bot sessions">
        {threads.map((thread) => {
          const active = thread.id === activeThreadId;
          const live = botLiveState(thread);
          const isEditing = editingId === thread.id;
          return (
            <div key={thread.id} className={`bot-tab-item${active ? " is-active" : ""}${thread.kind === "side" ? " is-side" : ""}`}>
              {isEditing ? (
                <input
                  className="bot-tab-rename"
                  value={draftTitle}
                  aria-label="Rename side session"
                  autoFocus
                  onChange={(e) => setDraftTitle(e.target.value)}
                  onBlur={() => void commitRename(thread)}
                  onKeyDown={(e) => onRenameKey(e, thread)}
                />
              ) : (
                <button
                  type="button"
                  role="tab"
                  aria-selected={active}
                  data-thread-id={thread.id}
                  data-thread-kind={thread.kind}
                  className="bot-tab-trigger"
                  onClick={() => { if (!active) onSelect(thread.id); }}
                  onDoubleClick={() => {
                    if (thread.kind === "side") {
                      setEditingId(thread.id);
                      setDraftTitle(thread.title);
                    }
                  }}
                  title={thread.kind === "main" ? "Main direct conversation" : `${thread.title} (double-click to rename)`}
                >
                  {live.live && <span className={`live-dot is-${live.tone}`} aria-hidden="true" />}
                  <span className="bot-tab-label">{thread.title}</span>
                  {thread.openAskCount > 0 ? (
                    <span className="bot-tab-badge is-warn" title="Needs your answer">{thread.openAskCount}</span>
                  ) : thread.unread > 0 ? (
                    <span className="bot-tab-badge" title={`${thread.unread} unread`}>{thread.unread}</span>
                  ) : null}
                </button>
              )}
              {thread.kind === "side" && !isEditing && (
                <button
                  type="button"
                  className="bot-tab-close"
                  aria-label={`Close ${thread.title}`}
                  title={`Close ${thread.title}`}
                  disabled={closingId === thread.id}
                  onClick={() => void closeSide(thread)}
                >
                  <Icon name="close" size={12} />
                </button>
              )}
            </div>
          );
        })}
        <button
          type="button"
          className="bot-tab-add"
          aria-label="New side session"
          title="New side session"
          disabled={creating}
          onClick={() => void createSide()}
        >
          <Icon name={creating ? "spinner" : "plus"} size={13} className={creating ? "spin-icon" : undefined} />
        </button>
      </div>
      <div className="bot-tab-actions">
        <button
          type="button"
          className="bot-tab-reset"
          data-action={isMain ? "new-main-session" : "new-tab-session"}
          disabled={busy}
          title={isMain ? "Start a fresh main session (keeps history above a New session divider)" : "Start a fresh session in this side tab"}
          onClick={onNewSession}
        >
          <Icon name="reset" size={13} />
          <span>{isMain ? "New main session" : "New session"}</span>
        </button>
      </div>
    </div>
  );
}
