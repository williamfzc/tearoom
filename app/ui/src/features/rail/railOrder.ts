// Persistent client-side ordering and pointer-event drag-and-drop for left-rail Bots and Projects.
// Uses Pointer Events (with a 5px drag threshold) so dragging works reliably in macOS WKWebView and Chromium.
import { useEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";

export type RailOrderKind = "bots" | "projects";

export interface RowDragHandlers {
  orderKind?: RailOrderKind;
  orderKey?: string;
  isDragging?: boolean;
  dropPos?: "before" | "after" | null;
  onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
  onClickCapture?: (event: MouseEvent<HTMLElement>) => void;
}

const STORAGE_PREFIX = "tearoom.rail.order.";
const DRAG_THRESHOLD_PX = 5;

export function readRailOrder(kind: RailOrderKind): string[] {
  try {
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${kind}`);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function saveRailOrder(kind: RailOrderKind, keys: string[]): void {
  try {
    window.localStorage.setItem(`${STORAGE_PREFIX}${kind}`, JSON.stringify(keys));
  } catch {
    // Ignore storage errors in restricted contexts.
  }
}

export function applyRailOrder<T extends { key: string }>(items: T[], savedOrder: string[]): T[] {
  if (!savedOrder.length || items.length <= 1) return items;
  const rank = new Map(savedOrder.map((key, idx) => [key, idx]));
  return [...items].sort((a, b) => {
    const ra = rank.get(a.key);
    const rb = rank.get(b.key);
    if (ra !== undefined && rb !== undefined) return ra - rb;
    if (ra !== undefined) return -1;
    if (rb !== undefined) return 1;
    return 0;
  });
}

export function reorderKeys(
  keys: string[],
  draggedKey: string,
  targetKey: string,
  position: "before" | "after",
): string[] {
  if (draggedKey === targetKey) return keys;
  const fromIdx = keys.indexOf(draggedKey);
  if (fromIdx === -1 || !keys.includes(targetKey)) return keys;
  const next = keys.filter((key) => key !== draggedKey);
  const targetIdx = next.indexOf(targetKey);
  const insertAt = position === "before" ? targetIdx : targetIdx + 1;
  next.splice(insertAt, 0, draggedKey);
  return next;
}

export function useRailOrdering() {
  const [botOrder, setBotOrder] = useState<string[]>(() => readRailOrder("bots"));
  const [projectOrder, setProjectOrder] = useState<string[]>(() => readRailOrder("projects"));
  const [dragState, setDragState] = useState<{ kind: RailOrderKind; key: string } | null>(null);
  const [dropTarget, setDropTarget] = useState<{ kind: RailOrderKind; key: string; pos: "before" | "after" } | null>(null);
  const suppressClickRef = useRef(false);
  const cleanupRef = useRef<(() => void) | null>(null);

  useEffect(() => () => { cleanupRef.current?.(); }, []);

  const dragHandlersFor = (kind: RailOrderKind, key: string, keys: string[]): RowDragHandlers => ({
    orderKind: kind,
    orderKey: key,
    isDragging: dragState?.kind === kind && dragState.key === key,
    dropPos: dropTarget?.kind === kind && dropTarget.key === key ? dropTarget.pos : null,
    onClickCapture: (event) => {
      if (!suppressClickRef.current) return;
      suppressClickRef.current = false;
      event.preventDefault();
      event.stopPropagation();
    },
    onPointerDown: (event) => {
      if (keys.length <= 1 || event.button !== 0) return;
      if ((event.target as Element | null)?.closest(".rail-row-actions, .rail-folder-toggle")) return;
      cleanupRef.current?.();
      const pointerId = event.pointerId;
      const startY = event.clientY;
      let active = false;
      let latestTarget: { key: string; pos: "before" | "after" } | null = null;

      const onMove = (moveEvent: globalThis.PointerEvent) => {
        if (moveEvent.pointerId !== pointerId) return;
        if (!active) {
          if (Math.abs(moveEvent.clientY - startY) < DRAG_THRESHOLD_PX) return;
          active = true;
          suppressClickRef.current = true;
          document.body.classList.add("is-rail-reordering");
          setDragState({ kind, key });
        }
        const hit = document.elementFromPoint(moveEvent.clientX, moveEvent.clientY)
          ?.closest<HTMLElement>(`[data-rail-order-kind="${kind}"]`);
        const targetKey = hit?.dataset.railOrderKey;
        if (!hit || !targetKey || targetKey === key) {
          latestTarget = null;
          setDropTarget(null);
          return;
        }
        const rect = hit.getBoundingClientRect();
        const pos: "before" | "after" = moveEvent.clientY < rect.top + rect.height / 2 ? "before" : "after";
        latestTarget = { key: targetKey, pos };
        setDropTarget((prev) => (prev?.kind === kind && prev.key === targetKey && prev.pos === pos ? prev : { kind, key: targetKey, pos }));
      };

      const finish = (endEvent: globalThis.PointerEvent, commit: boolean) => {
        if (endEvent.pointerId !== pointerId) return;
        cleanup();
        if (active) {
          if (commit && latestTarget) {
            const next = reorderKeys(keys, key, latestTarget.key, latestTarget.pos);
            if (kind === "bots") { setBotOrder(next); saveRailOrder("bots", next); }
            else { setProjectOrder(next); saveRailOrder("projects", next); }
          }
          window.setTimeout(() => { suppressClickRef.current = false; }, 0);
        }
        setDragState(null);
        setDropTarget(null);
      };

      const onUp = (ev: globalThis.PointerEvent) => finish(ev, true);
      const onCancel = (ev: globalThis.PointerEvent) => finish(ev, false);
      const cleanup = () => {
        document.body.classList.remove("is-rail-reordering");
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onCancel);
        cleanupRef.current = null;
      };
      cleanupRef.current = cleanup;
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onCancel);
    },
  });

  return { botOrder, projectOrder, dragHandlersFor };
}
