// Viewport-safe desktop context menu in the Outside UI layer.
// Suppresses the default browser/WebView menu globally and renders Tearoom actions.
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";

export type ContextMenuItem =
  | { kind?: "item"; label: string; action: () => void | Promise<void>; danger?: boolean; disabled?: boolean }
  | { kind: "separator" };

type OpenMenu = (event: ReactMouseEvent, items: ContextMenuItem[]) => void;

interface MenuState {
  x: number;
  y: number;
  items: ContextMenuItem[];
}

const ContextMenuCtx = createContext<OpenMenu>(() => {});
const TEXT_INPUT_TYPES = new Set(["", "text", "search", "url", "email", "tel", "password", "number"]);

function normalizeItems(raw: ContextMenuItem[]): ContextMenuItem[] {
  const out: ContextMenuItem[] = [];
  for (const item of raw) {
    if (item.kind === "separator") {
      if (out.length && out[out.length - 1]?.kind !== "separator") out.push(item);
    } else {
      out.push(item);
    }
  }
  while (out.length && out[out.length - 1]?.kind === "separator") out.pop();
  return out;
}

function isEditableInput(el: Element | null): el is HTMLInputElement | HTMLTextAreaElement {
  if (el instanceof HTMLTextAreaElement) return true;
  return el instanceof HTMLInputElement && TEXT_INPUT_TYPES.has((el.type || "").toLowerCase());
}

function editableTarget(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  if (isEditableInput(target)) return target;
  const editable = target.closest<HTMLElement>('[contenteditable="true"], [contenteditable=""]');
  return editable;
}

function selectedTextFor(el: HTMLElement): string {
  if (isEditableInput(el)) {
    const start = el.selectionStart ?? 0;
    const end = el.selectionEnd ?? 0;
    return end > start ? el.value.slice(start, end) : "";
  }
  return window.getSelection()?.toString() ?? "";
}

export async function copyText(text: string) {
  if (!text) return;
  try { await navigator.clipboard.writeText(text); } catch { /* clipboard unavailable */ }
}

async function pasteInto(el: HTMLElement) {
  el.focus({ preventScroll: true });
  let text = "";
  try { text = await navigator.clipboard.readText(); } catch { return; }
  if (!text) return;
  if (document.execCommand("insertText", false, text)) return;
  if (isEditableInput(el)) {
    const start = el.selectionStart ?? el.value.length;
    const end = el.selectionEnd ?? el.value.length;
    el.setRangeText(text, start, end, "end");
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

function buildEditItems(el: HTMLElement): ContextMenuItem[] {
  const readOnly = isEditableInput(el) ? (el.readOnly || el.disabled) : false;
  const selected = selectedTextFor(el);
  const hasSelection = selected.length > 0;
  return [
    {
      label: "Cut",
      disabled: !hasSelection || readOnly,
      action: async () => {
        await copyText(selected);
        el.focus({ preventScroll: true });
        if (!document.execCommand("delete") && isEditableInput(el)) {
          const start = el.selectionStart ?? 0;
          const end = el.selectionEnd ?? 0;
          el.setRangeText("", start, end, "end");
          el.dispatchEvent(new Event("input", { bubbles: true }));
        }
      },
    },
    { label: "Copy", disabled: !hasSelection, action: () => copyText(selected) },
    { label: "Paste", disabled: readOnly, action: () => pasteInto(el) },
    { kind: "separator" },
    {
      label: "Select all",
      action: () => {
        el.focus({ preventScroll: true });
        if (isEditableInput(el)) el.select();
        else document.execCommand("selectAll");
      },
    },
  ];
}

export function useContextMenu(): OpenMenu {
  return useContext(ContextMenuCtx);
}

export function ContextMenuProvider({ children }: { children: ReactNode }) {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const returnFocusRef = useRef<HTMLElement | null>(null);
  const handledEventRef = useRef<Event | null>(null);

  const close = useCallback((restoreFocus = false) => {
    setMenu(null);
    if (restoreFocus && returnFocusRef.current?.isConnected) {
      returnFocusRef.current.focus({ preventScroll: true });
    }
  }, []);

  const show = useCallback((x: number, y: number, raw: ContextMenuItem[]) => {
    const items = normalizeItems(raw);
    if (!items.length) { setMenu(null); return; }
    const active = document.activeElement;
    returnFocusRef.current = active instanceof HTMLElement ? active : null;
    setMenu({ x, y, items });
  }, []);

  const open: OpenMenu = useCallback((event, items) => {
    event.preventDefault();
    event.stopPropagation();
    handledEventRef.current = event.nativeEvent;
    show(event.clientX, event.clientY, items);
  }, [show]);

  useEffect(() => {
    const onGlobalContextMenu = (event: MouseEvent) => {
      if (handledEventRef.current === event || event.defaultPrevented) return;
      event.preventDefault();
      const editable = editableTarget(event.target);
      if (editable) {
        show(event.clientX, event.clientY, buildEditItems(editable));
        return;
      }
      const selection = window.getSelection()?.toString() ?? "";
      if (selection.trim()) {
        show(event.clientX, event.clientY, [{ label: "Copy", action: () => copyText(selection) }]);
        return;
      }
      setMenu(null);
    };
    window.addEventListener("contextmenu", onGlobalContextMenu);
    return () => window.removeEventListener("contextmenu", onGlobalContextMenu);
  }, [show]);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!menu || !el) return;
    if (typeof el.showPopover === "function") {
      try { if (!el.matches(":popover-open")) el.showPopover(); } catch { /* fallback to fixed z-index */ }
    }
    const pad = 8;
    const rect = el.getBoundingClientRect();
    const left = Math.max(pad, Math.min(menu.x, window.innerWidth - rect.width - pad));
    const top = Math.max(pad, Math.min(menu.y, window.innerHeight - rect.height - pad));
    el.style.left = `${Math.round(left)}px`;
    el.style.top = `${Math.round(top)}px`;
    const first = el.querySelector<HTMLButtonElement>('[role="menuitem"]:not(:disabled)');
    first?.focus({ preventScroll: true });
    return () => {
      if (typeof el.hidePopover === "function") {
        try { if (el.matches(":popover-open")) el.hidePopover(); } catch { /* ignore */ }
      }
    };
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const onPointerDown = (event: PointerEvent) => {
      if (menuRef.current && event.target instanceof Node && menuRef.current.contains(event.target)) return;
      event.stopPropagation();
      close(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const el = menuRef.current;
      if (!el) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        close(true);
        return;
      }
      if (event.key === "Tab") { close(false); return; }
      const buttons = Array.from(el.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)'));
      if (!buttons.length) return;
      const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === "ArrowDown") {
        event.preventDefault();
        buttons[(idx + 1 + buttons.length) % buttons.length]?.focus({ preventScroll: true });
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        buttons[(idx - 1 + buttons.length) % buttons.length]?.focus({ preventScroll: true });
      } else if (event.key === "Home") {
        event.preventDefault();
        buttons[0]?.focus({ preventScroll: true });
      } else if (event.key === "End") {
        event.preventDefault();
        buttons[buttons.length - 1]?.focus({ preventScroll: true });
      }
    };
    const dismiss = () => close(false);
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("scroll", dismiss, true);
    window.addEventListener("resize", dismiss);
    window.addEventListener("blur", dismiss);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("scroll", dismiss, true);
      window.removeEventListener("resize", dismiss);
      window.removeEventListener("blur", dismiss);
    };
  }, [menu, close]);

  return (
    <ContextMenuCtx.Provider value={open}>
      {children}
      {menu && (
        <div
          ref={menuRef}
          role="menu"
          aria-label="Context menu"
          popover="manual"
          className="menu-panel floating-menu context-menu"
          style={{ left: menu.x, top: menu.y }}
          onContextMenu={(event) => { event.preventDefault(); event.stopPropagation(); }}
        >
          {menu.items.map((item, index) => item.kind === "separator" ? (
            <div key={`sep-${index}`} role="separator" className="menu-separator" />
          ) : (
            <button
              key={`${item.label}-${index}`}
              type="button"
              role="menuitem"
              className={`menu-item${item.danger ? " danger" : ""}`}
              disabled={item.disabled}
              onClick={() => { close(false); void item.action(); }}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}
    </ContextMenuCtx.Provider>
  );
}
