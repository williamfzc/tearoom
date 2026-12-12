/**
 * Docked open-ask ('Needs your answer') surface anchored above the Bot Direct Chat composer.
 * Consolidates pending asks with multi-ask paging, jump-to-record, and collapse/expand controls.
 */
import { useEffect, useState } from "react";
import { idempotency, transport } from "../../ipc/transport";
import type { OpenAsk, RecordDto } from "../../ipc/types";
import { DecisionCard } from "../../components/DecisionCard";
import { Icon } from "../../components/Icon";
import type { TaskLinkProps } from "../../components/RichText";

export interface ThreadAskDockProps {
  project: string;
  openAsks: OpenAsk[];
  recordMap: Map<number, RecordDto>;
  names: Map<string, string>;
  links?: TaskLinkProps;
  act: (operation: () => Promise<unknown>) => Promise<boolean>;
  activeSeq?: number | null;
  onSelectSeq?: (seq: number) => void;
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  onJump?: (seq: number) => void;
}

export function resolveActiveAskIndex(
  openAsks: OpenAsk[],
  activeSeq?: number | null,
  fallbackIndex = 0,
): number {
  if (!openAsks.length) return -1;
  if (activeSeq != null) {
    const idx = openAsks.findIndex((ask) => ask.seq === activeSeq);
    if (idx >= 0) return idx;
  }
  return Math.max(0, Math.min(fallbackIndex, openAsks.length - 1));
}

export function ThreadAskDock({
  project,
  openAsks,
  recordMap,
  names,
  links,
  act,
  activeSeq,
  onSelectSeq,
  expanded,
  onExpandedChange,
  onJump,
}: ThreadAskDockProps) {
  const [internalSeq, setInternalSeq] = useState<number | null>(null);
  const [fallbackIndex, setFallbackIndex] = useState(0);
  const [internalExpanded, setInternalExpanded] = useState(true);

  const controlledSeq = activeSeq !== undefined ? activeSeq : internalSeq;
  const isExpanded = expanded !== undefined ? expanded : internalExpanded;
  const resolvedIndex = resolveActiveAskIndex(openAsks, controlledSeq, fallbackIndex);

  useEffect(() => {
    if (resolvedIndex >= 0 && resolvedIndex !== fallbackIndex) {
      setFallbackIndex(resolvedIndex);
    }
  }, [resolvedIndex, fallbackIndex]);

  if (resolvedIndex < 0) return null;

  const activeAsk = openAsks[resolvedIndex]!;
  const count = openAsks.length;
  const record = recordMap.get(activeAsk.seq);
  const authorName = activeAsk.author === "owner" ? "You" : names.get(activeAsk.author) || activeAsk.author;
  const authorLabel = activeAsk.author === "owner" ? "You" : `@${authorName}`;
  const question = activeAsk.text
    || (record ? (typeof record.content === "string" ? record.content : record.content.text) : "")
    || "";

  const selectIndex = (nextIndex: number) => {
    const clamped = Math.max(0, Math.min(nextIndex, count - 1));
    const nextAsk = openAsks[clamped];
    if (!nextAsk) return;
    setFallbackIndex(clamped);
    if (activeSeq === undefined) setInternalSeq(nextAsk.seq);
    onSelectSeq?.(nextAsk.seq);
  };

  const setExpanded = (next: boolean) => {
    if (expanded === undefined) setInternalExpanded(next);
    onExpandedChange?.(next);
  };

  return (
    <section
      className={`ask-dock${isExpanded ? "" : " is-collapsed"}`}
      aria-label="Needs your answer"
      data-ask-count={count}
      data-active-ask={activeAsk.seq}
    >
      {!isExpanded ? (
        <button
          type="button"
          className="ask-dock-collapsed"
          aria-expanded={false}
          aria-label={`Expand ${count} pending ${count === 1 ? "question" : "questions"}`}
          onClick={() => setExpanded(true)}
        >
          <span className="live-dot is-needs" aria-hidden="true" />
          <span className="ask-dock-title">Needs your answer</span>
          <span className="ask-dock-count">{count}</span>
          <Icon name="chevron" size={14} className="ask-dock-chevron is-collapsed" />
        </button>
      ) : (
        <>
          <div className="ask-dock-head">
            <div className="ask-dock-heading">
              <span className="live-dot is-needs" aria-hidden="true" />
              <span className="ask-dock-title">Needs your answer</span>
              <span className="ask-dock-author">{authorLabel}</span>
            </div>
            <div className="ask-dock-controls">
              {count > 1 && (
                <div className="ask-dock-pager" role="group" aria-label="Pending questions">
                  <button
                    type="button"
                    className="ask-dock-icon-btn"
                    aria-label="Previous question"
                    title="Previous question"
                    disabled={resolvedIndex <= 0}
                    onClick={() => selectIndex(resolvedIndex - 1)}
                  >
                    <Icon name="chevron" size={13} className="ask-dock-chevron-prev" />
                  </button>
                  <span className="ask-dock-progress" aria-live="polite">{resolvedIndex + 1} / {count}</span>
                  <button
                    type="button"
                    className="ask-dock-icon-btn"
                    aria-label="Next question"
                    title="Next question"
                    disabled={resolvedIndex >= count - 1}
                    onClick={() => selectIndex(resolvedIndex + 1)}
                  >
                    <Icon name="chevron" size={13} />
                  </button>
                </div>
              )}
              {onJump && (
                <button
                  type="button"
                  className="ask-dock-jump"
                  title={`Jump to e${activeAsk.seq}`}
                  onClick={() => onJump(activeAsk.seq)}
                >
                  Jump to e{activeAsk.seq}
                </button>
              )}
              <button
                type="button"
                className="ask-dock-icon-btn"
                aria-expanded={true}
                aria-label="Collapse questions"
                title="Collapse"
                onClick={() => setExpanded(false)}
              >
                <Icon name="chevron" size={14} className="ask-dock-chevron is-expanded" />
              </button>
            </div>
          </div>
          <div className="ask-dock-body">
            <DecisionCard
              key={activeAsk.seq}
              seq={activeAsk.seq}
              authorLabel={authorLabel}
              question={question}
              options={Array.isArray(activeAsk.options) ? activeAsk.options : []}
              questions={Array.isArray(activeAsk.questions) ? activeAsk.questions : undefined}
              links={links}
              hideHeader
              onSubmit={(text) => act(() => transport.projectSend({
                project,
                text,
                to: [activeAsk.author],
                replyTo: activeAsk.seq,
                idempotencyKey: idempotency("ask-reply"),
              }))}
              onSkip={() => act(() => transport.projectSend({
                project,
                json: JSON.stringify({ text: "Skipped", reply_to: activeAsk.seq, quiet: true, ask_action: "skip" }),
                idempotencyKey: idempotency(`ask-skip-${activeAsk.seq}`),
              }))}
            />
          </div>
        </>
      )}
    </section>
  );
}
