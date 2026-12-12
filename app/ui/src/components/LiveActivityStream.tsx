/**
 * Live activity trail displaying recent steps and the latest status directly.
 * Shared by Bot Direct Chat working cards and Task Side Peek active Workers.
 */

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

export function LiveActivityStream({ trail, detail, compact }: LiveActivityStreamProps) {
  const lines = normalizeActivityTrail(trail, detail, compact ? 2 : 3);
  const current = lines.at(-1) ?? "";
  const previous = lines.slice(0, -1);
  if (!current) return null;
  return <div className={`activity-stream${compact ? " is-compact" : ""}`} aria-live="polite">
    {previous.map((line, index) => (
      <span key={`${index}:${line}`} className="activity-stream-prev" title={line}>{line}</span>
    ))}
    <span className="activity-stream-current" title={current}>{current}</span>
  </div>;
}
