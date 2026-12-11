/**
 * Live activity trail with a calm typewriter reveal for the latest step.
 * Shared by Bot Direct Chat working cards and Task Side Peek active Workers.
 */
import { useEffect, useRef, useState } from "react";

export interface LiveActivityStreamProps {
  /** Ordered recent steps from hc (oldest -> newest). */
  trail?: string[] | null;
  /** Fallback single activity string when no trail is present. */
  detail?: string | null;
  /** Compact 2-line layout for Task Side Peek Worker rows. */
  compact?: boolean;
}

const INTERNAL_NOISE = ["background notification", "tearoom hook", "inbox ack"];

function isInternalNoise(text: string): boolean {
  const lower = text.toLowerCase();
  return INTERNAL_NOISE.some((marker) => lower.includes(marker));
}

export function normalizeActivityTrail(
  trail?: string[] | null,
  detail?: string | null,
  maxLines = 3,
): string[] {
  const lines: string[] = [];
  for (const raw of trail ?? []) {
    const text = String(raw || "").trim();
    if (text && !isInternalNoise(text) && lines.at(-1) !== text) lines.push(text);
  }
  const fallback = String(detail || "").trim();
  if (fallback && !isInternalNoise(fallback) && lines.at(-1) !== fallback) lines.push(fallback);
  return lines.slice(-maxLines);
}

function commonPrefixLength(a: string, b: string): number {
  const limit = Math.min(a.length, b.length);
  let i = 0;
  while (i < limit && a.charCodeAt(i) === b.charCodeAt(i)) i += 1;
  return i;
}

function prefersReducedMotion(): boolean {
  return typeof window !== "undefined"
    && typeof window.matchMedia === "function"
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function useTypedText(target: string): { shown: string; typing: boolean } {
  const reduced = prefersReducedMotion();
  const [count, setCount] = useState(() => (reduced ? target.length : 0));
  const prevTarget = useRef("");

  useEffect(() => {
    if (reduced || !target) {
      prevTarget.current = target;
      setCount(target.length);
      return;
    }
    const start = prevTarget.current ? commonPrefixLength(prevTarget.current, target) : 0;
    prevTarget.current = target;
    let current = start;
    setCount(current);
    if (current >= target.length) return;
    const remaining = target.length - current;
    const stepMs = Math.max(10, Math.min(22, Math.round(520 / Math.max(remaining, 1))));
    const timer = window.setInterval(() => {
      current += 1;
      setCount(current);
      if (current >= target.length) window.clearInterval(timer);
    }, stepMs);
    return () => window.clearInterval(timer);
  }, [target, reduced]);

  const shown = target.slice(0, count);
  return { shown, typing: !reduced && count < target.length };
}

export function LiveActivityStream({ trail, detail, compact }: LiveActivityStreamProps) {
  const lines = normalizeActivityTrail(trail, detail, compact ? 2 : 3);
  const current = lines.at(-1) ?? "";
  const previous = lines.slice(0, -1);
  const { shown, typing } = useTypedText(current);
  if (!current) return null;
  return <div className={`activity-stream${compact ? " is-compact" : ""}`} aria-live="polite">
    {previous.map((line, index) => (
      <span key={`${index}:${line}`} className="activity-stream-prev" title={line}>{line}</span>
    ))}
    <span className="activity-stream-current" title={current}>
      {shown}
      {typing && <span className="activity-caret" aria-hidden="true" />}
    </span>
  </div>;
}
