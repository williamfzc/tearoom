/**
 * Inline session tabs and `+` menu inside the Bot Direct Chat header.
 * Stays silent at rest (no `[Main]` pill when no Side sessions exist),
 * revealing the `+` menu trigger on header hover/focus and rendering
 * compact browser-like inline tabs once Side sessions are open.
 */
import { useState, type KeyboardEvent } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import { useContextMenu } from "../../components/ContextMenu";
import { useConfirm } from "../../components/WorkspaceDialog";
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
  const openMenu = useContextMenu();
  const confirm = useConfirm();
  const [creating, setCreating] = useState(false);
  const [closingId, setClosingId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState("");
  const threads = defaultThreads(bot);
  const hasTabs = threads.length > 1 || threads.some((t) => t.kind === "side");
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
    if (hasActivity && !await confirm({
      title: `Close side session “${thread.title}”?`,
      message: "Its transcript will be deleted.",
      confirmLabel: "Close session",
      danger: true,
    })) {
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

  const onTabKey = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const nextIndex = event.key === "Home" ? 0 : event.key === "End" ? threads.length - 1
      : event.key === "ArrowLeft" ? (index + threads.length - 1) % threads.length
        : event.key === "ArrowRight" ? (index + 1) % threads.length : undefined;
    if (nextIndex === undefined) return;
    event.preventDefault();
    const target = threads[nextIndex];
    if (!target) return;
    onSelect(target.id);
    event.currentTarget.closest(".bot-tab-strip")
      ?.querySelector<HTMLButtonElement>(`[role="tab"][data-thread-id="${target.id}"]`)?.focus();
  };

  return (
    <div className={`bot-tab-bar${hasTabs ? " has-tabs" : ""}`}>
      {hasTabs && (
        <div className="bot-tab-strip" role="tablist" aria-label="Bot sessions">
          {threads.map((thread, index) => {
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
                    tabIndex={active ? 0 : -1}
                    data-thread-id={thread.id}
                    data-thread-kind={thread.kind}
                    className="bot-tab-trigger"
                    onClick={() => { if (!active) onSelect(thread.id); }}
                    onKeyDown={(e) => onTabKey(e, index)}
                    onDoubleClick={() => {
                      if (thread.kind === "side") {
                        setEditingId(thread.id);
                        setDraftTitle(thread.title);
                      }
                    }}
                    onContextMenu={(event) => openMenu(event, thread.kind === "side" ? [
                      { label: "Rename", action: () => { setEditingId(thread.id); setDraftTitle(thread.title); } },
                      { label: "New session", action: async () => { if (active) { onNewSession(); return; } try { await transport.projectNewSession({ project: thread.id, bot: bot.id, confirm: true }); await onRefresh?.(); } catch (error) { onError?.(error); } } },
                      { kind: "separator" },
                      { label: "Close side session", danger: true, action: () => closeSide(thread) },
                    ] : [
                      { label: "New main session", action: async () => { if (active) { onNewSession(); return; } try { await transport.projectNewSession({ project: thread.id, bot: bot.id, confirm: true }); await onRefresh?.(); } catch (error) { onError?.(error); } } },
                      { label: "New side session", action: createSide },
                    ])}
                    title={thread.kind === "main" ? "Main direct conversation" : `${thread.title} (double-click to rename)`}
                  >
                    {thread.openAskCount === 0 && live.live && <span className={`live-dot is-${live.tone}`} aria-hidden="true" />}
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
        </div>
      )}
      <DropdownMenu.Root modal={false}>
        <DropdownMenu.Trigger asChild>
          <button
            type="button"
            className="bot-tab-add"
            aria-label="New session"
            title="New session"
            disabled={creating || busy}
          >
            <Icon name={creating || busy ? "spinner" : "plus"} size={13} className={creating || busy ? "spin-icon" : undefined} />
          </button>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content className="menu-panel floating-menu" align="start" sideOffset={5}>
            <DropdownMenu.Item className="menu-item" data-action="new-side-session" disabled={creating} onSelect={() => void createSide()}>
              <Icon name="plus" size={14} className="menu-item-icon" />
              <span>New side session</span>
            </DropdownMenu.Item>
            <DropdownMenu.Item
              className="menu-item"
              data-action={isMain ? "new-main-session" : "new-tab-session"}
              disabled={busy}
              onSelect={onNewSession}
            >
              <Icon name="reset" size={14} className="menu-item-icon" />
              <span>{isMain ? "New main session" : "Reset this session"}</span>
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </div>
  );
}
