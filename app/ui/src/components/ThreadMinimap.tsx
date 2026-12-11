// Vertical dot-minimap navigator for long Bot Direct Chat threads.
// Tracks scroll position and supports previews, click-to-jump, and drag navigation.
import { useEffect, useRef, useState } from "react";
import type { PointerEvent, RefObject } from "react";

export interface MinimapItem {
  seq: number;
  title: string;
  preview: string;
  time: string;
}

export function ThreadMinimap({ items, scrollRef }: {
  items: MinimapItem[];
  scrollRef: RefObject<HTMLDivElement | null>;
}) {
  const drag = useRef<{ pointer: number; startY: number; moved: boolean } | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const [hoveredIndex, setHoveredIndex] = useState<number | null>(null);
  const [scrollable, setScrollable] = useState(false);

  useEffect(() => {
    const container = scrollRef.current;
    if (!container || items.length < 6) {
      setScrollable(false);
      return;
    }
    const syncScrollable = () => {
      setScrollable(container.scrollHeight > container.clientHeight + 80);
    };
    syncScrollable();
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(syncScrollable) : null;
    observer?.observe(container);
    for (const child of Array.from(container.children)) observer?.observe(child);
    return () => observer?.disconnect();
  }, [items.length, scrollRef]);

  useEffect(() => {
    const container = scrollRef.current;
    if (!container || items.length < 6 || !scrollable) return;
    const records = new Map(Array.from(container.querySelectorAll<HTMLElement>("[data-seq]"),
      (node) => [Number(node.dataset.seq), node]));
    const nodes = items.map(({ seq }) => records.get(seq));
    const updateActive = () => {
      if (drag.current?.moved) return;
      const { scrollTop, scrollHeight, clientHeight } = container;
      if (scrollTop <= 0) {
        setActiveIndex(0);
        return;
      }
      if (scrollHeight > clientHeight && scrollTop + clientHeight >= scrollHeight - 24) {
        setActiveIndex(items.length - 1);
        return;
      }
      const containerTop = container.getBoundingClientRect().top;
      const threshold = clientHeight * 0.45;
      let current = 0;
      for (let index = 0; index < items.length; index++) {
        const node = nodes[index];
        if (!node) continue;
        if (node.getBoundingClientRect().top - containerTop > threshold) break;
        current = index;
      }
      setActiveIndex(current);
    };
    updateActive();
    container.addEventListener("scroll", updateActive, { passive: true });
    return () => container.removeEventListener("scroll", updateActive);
  }, [items, scrollRef, scrollable]);

  if (items.length < 6 || !scrollable) return null;
  const dotCount = Math.min(9, items.length);
  const lastIndex = items.length - 1;
  const activeDot = Math.round(activeIndex * (dotCount - 1) / lastIndex);
  const previewItem = hoveredIndex != null ? items[hoveredIndex] : null;

  function jumpTo(index: number, behavior: ScrollBehavior) {
    const item = items[index];
    const container = scrollRef.current;
    const target = item && container?.querySelector<HTMLElement>(`[data-seq="${item.seq}"]`);
    if (!container || !target) return;
    const top = index === 0 ? 0 : index === items.length - 1 ? container.scrollHeight
      : target.getBoundingClientRect().top - container.getBoundingClientRect().top + container.scrollTop;
    container.scrollTo({ top, behavior });
  }

  function dragTo(event: PointerEvent<HTMLDivElement>) {
    const gesture = drag.current;
    if (!gesture || event.pointerId !== gesture.pointer) return;
    if (!gesture.moved) {
      if (Math.abs(event.clientY - gesture.startY) < 5) return;
      gesture.moved = true;
      event.currentTarget.setPointerCapture(event.pointerId);
    }
    const { top, height } = event.currentTarget.getBoundingClientRect();
    const fraction = Math.max(0, Math.min(1, (event.clientY - top) / height));
    const index = Math.round(fraction * (items.length - 1));
    setActiveIndex(index);
    setHoveredIndex(index);
    jumpTo(index, "instant");
  }

  return (
    <nav className="thread-minimap" aria-label="Conversation turns"
      onMouseLeave={() => setHoveredIndex(null)}>
      {previewItem && hoveredIndex != null && (
        <div className="minimap-popover" role="tooltip">
          <div className="minimap-popover-title">{previewItem.title}</div>
          {previewItem.preview && <div className="minimap-popover-preview">{previewItem.preview}</div>}
          <div className="minimap-popover-meta">
            <span>{hoveredIndex + 1} of {items.length}</span>
            {previewItem.time && <span>{previewItem.time}</span>}
          </div>
        </div>
      )}
      <div className="minimap-dots"
        onPointerDown={(event) => {
          if (event.isPrimary && event.button === 0) {
            drag.current = { pointer: event.pointerId, startY: event.clientY, moved: false };
          }
        }}
        onPointerMove={dragTo}
        onPointerUp={() => { drag.current = null; }}
        onLostPointerCapture={() => { drag.current = null; }}
        onPointerLeave={() => { if (!drag.current?.moved) drag.current = null; }}>
        {Array.from({ length: dotCount }, (_, dot) => {
          const index = Math.round(dot * lastIndex / (dotCount - 1));
          const item = items[index]!;
          return (
            <button
              key={item.seq}
              type="button"
              className={`minimap-dot${dot === activeDot ? " is-active" : ""}`}
              aria-current={dot === activeDot ? "location" : undefined}
              aria-label={`Jump to turn ${index + 1}: ${item.title}`}
              onMouseEnter={() => { if (!drag.current?.moved) setHoveredIndex(index); }}
              onFocus={() => setHoveredIndex(index)}
              onBlur={() => setHoveredIndex((current) => current === index ? null : current)}
              onClick={() => {
                const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
                jumpTo(index, reducedMotion ? "instant" : "smooth");
              }}
            />
          );
        })}
      </div>
    </nav>
  );
}
