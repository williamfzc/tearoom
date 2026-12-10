/**
 * Scroll geometry that keeps the Direct Chat transcript pinned to the newest Record.
 * Pure rules so the pinning behavior is testable without a browser.
 */

export const STICK_THRESHOLD_PX = 80;

export interface ScrollMetrics {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

function distanceFromBottom({ scrollTop, scrollHeight, clientHeight }: ScrollMetrics): number {
  return Math.max(0, scrollHeight - scrollTop - clientHeight);
}

/**
 * Whether the transcript should stay pinned after a scroll event.
 * Reaching the threshold pins, moving upward unpins, and moving down keeps the
 * current intent so the transcript's own scroll toward the bottom cannot unpin it.
 */
export function nextStickState(stick: boolean, previousTop: number, metrics: ScrollMetrics, threshold = STICK_THRESHOLD_PX): boolean {
  if (distanceFromBottom(metrics) <= threshold) return true;
  if (metrics.scrollTop < previousTop) return false;
  return stick;
}
