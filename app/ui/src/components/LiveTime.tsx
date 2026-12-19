// Lightweight elapsed and relative timestamps in the desktop renderer.
// Visible timestamps share one timer and update without replacing surrounding UI.
import { useSyncExternalStore } from "react";
import { formatDuration, formatFullTime, formatRelativeTime } from "../presentation";

const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | undefined;
let tick = 0;

function subscribe(listener: () => void) {
  listeners.add(listener);
  timer ??= setInterval(() => {
    if (document.hidden) return;
    tick += 1;
    for (const update of listeners) update();
  }, 1000);
  return () => {
    listeners.delete(listener);
    if (!listeners.size) { clearInterval(timer); timer = undefined; }
  };
}

export function LiveTime({ at, since, compact, className }: {
  at?: string | null; since?: number | null; compact?: boolean; className?: string;
}) {
  useSyncExternalStore(subscribe, () => tick, () => 0);
  if (since != null) return <span className={className ?? "live-elapsed"} data-live-since={since}>{formatDuration(since)}</span>;
  if (!at) return null;
  return <span className={className} data-relative-time={at} title={formatFullTime(at)}>{formatRelativeTime(at, { compact })}</span>;
}
