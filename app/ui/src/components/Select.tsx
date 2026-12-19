// Unified custom Select dropdown in the Outside UI layer.
// Shares the floating menu grammar with ContextMenu and DropdownMenu across all platforms.
import { forwardRef, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Icon, type IconName } from "./Icon";

export interface SelectOption {
  value: string;
  label: string;
  icon?: IconName;
  disabled?: boolean;
}

export interface SelectGroup {
  label: string;
  options: SelectOption[];
}

export interface SelectProps {
  value: string;
  onChange: (value: string) => void;
  options: Array<SelectOption | SelectGroup>;
  name?: string;
  id?: string;
  className?: string;
  "aria-label"?: string;
  "aria-describedby"?: string;
  autoFocus?: boolean;
  disabled?: boolean;
  placeholder?: string;
}

function isGroup(item: SelectOption | SelectGroup): item is SelectGroup {
  return "options" in item;
}

export const Select = forwardRef<HTMLButtonElement, SelectProps>(function Select(props, forwardedRef) {
  const {
    value, onChange, options, name, id, className = "text-input",
    "aria-label": ariaLabel, "aria-describedby": ariaDescribedBy,
    autoFocus, disabled, placeholder = "Select…",
  } = props;
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();

  const setTriggerRef = useCallback((node: HTMLButtonElement | null) => {
    triggerRef.current = node;
    if (typeof forwardedRef === "function") forwardedRef(node);
    else if (forwardedRef) forwardedRef.current = node;
  }, [forwardedRef]);

  const flat = useMemo(
    () => options.flatMap((entry) => isGroup(entry) ? entry.options : [entry]),
    [options],
  );
  const selected = flat.find((opt) => opt.value === value);

  const close = useCallback((restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus) triggerRef.current?.focus({ preventScroll: true });
  }, []);

  const choose = useCallback((next: string) => {
    close(true);
    if (next !== value) onChange(next);
  }, [close, onChange, value]);

  useLayoutEffect(() => {
    const el = listRef.current;
    const trigger = triggerRef.current;
    if (!open || !el || !trigger) return;
    if (typeof el.showPopover === "function") {
      try { if (!el.matches(":popover-open")) el.showPopover(); } catch { /* fallback to fixed z-index */ }
    }
    const pad = 8;
    const gap = 4;
    const rect = trigger.getBoundingClientRect();
    el.style.minWidth = `${Math.max(Math.round(rect.width), 160)}px`;
    const menuRect = el.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom - pad;
    const spaceAbove = rect.top - pad;
    const top = spaceBelow >= menuRect.height + gap || spaceBelow >= spaceAbove
      ? Math.min(rect.bottom + gap, window.innerHeight - menuRect.height - pad)
      : Math.max(pad, rect.top - menuRect.height - gap);
    const left = Math.max(pad, Math.min(rect.left, window.innerWidth - menuRect.width - pad));
    el.style.left = `${Math.round(left)}px`;
    el.style.top = `${Math.round(top)}px`;
    const active = el.querySelector<HTMLButtonElement>('[role="option"][aria-selected="true"]:not(:disabled)')
      ?? el.querySelector<HTMLButtonElement>('[role="option"]:not(:disabled)');
    active?.focus({ preventScroll: true });
    return () => {
      if (typeof el.hidePopover === "function") {
        try { if (el.matches(":popover-open")) el.hidePopover(); } catch { /* ignore */ }
      }
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target instanceof Node ? event.target : null;
      if (target && (listRef.current?.contains(target) || triggerRef.current?.contains(target))) return;
      event.stopPropagation();
      close(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const el = listRef.current;
      if (!el) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        close(true);
        return;
      }
      if (event.key === "Tab") { close(false); return; }
      const items = Array.from(el.querySelectorAll<HTMLButtonElement>('[role="option"]:not(:disabled)'));
      if (!items.length) return;
      const idx = items.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === "ArrowDown") {
        event.preventDefault();
        items[(idx + 1 + items.length) % items.length]?.focus({ preventScroll: true });
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        items[(idx - 1 + items.length) % items.length]?.focus({ preventScroll: true });
      } else if (event.key === "Home") {
        event.preventDefault();
        items[0]?.focus({ preventScroll: true });
      } else if (event.key === "End") {
        event.preventDefault();
        items[items.length - 1]?.focus({ preventScroll: true });
      }
    };
    const initialWidth = window.innerWidth;
    const onResize = () => {
      if (window.innerWidth !== initialWidth) close(false);
    };
    const dismiss = () => close(false);
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("blur", dismiss);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("blur", dismiss);
    };
  }, [open, close]);

  const renderOption = (opt: SelectOption) => {
    const isSelected = opt.value === value;
    return (
      <button
        key={opt.value}
        type="button"
        role="option"
        aria-selected={isSelected}
        data-value={opt.value}
        disabled={opt.disabled}
        className="menu-item select-option"
        onClick={() => choose(opt.value)}
      >
        <span className="select-option-label">
          {opt.icon && <Icon name={opt.icon} size={13} className="select-option-icon" />}
          <span className="select-option-text">{opt.label}</span>
        </span>
        {isSelected && <Icon name="check" size={13} className="select-option-check" />}
      </button>
    );
  };

  return (
    <>
      <button
        ref={setTriggerRef}
        id={id}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-label={ariaLabel}
        aria-describedby={ariaDescribedBy}
        data-select-name={name}
        data-value={value}
        autoFocus={autoFocus}
        disabled={disabled}
        className={`${className} select-trigger`}
        onClick={() => setOpen((current) => !current)}
        onKeyDown={(event) => {
          if (open) return;
          if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            setOpen(true);
            return;
          }
          if (event.key.length === 1 && !event.metaKey && !event.ctrlKey && !event.altKey) {
            const needle = event.key.toLowerCase();
            const enabled = flat.filter((opt) => !opt.disabled);
            const cur = enabled.findIndex((opt) => opt.value === value);
            const ordered = cur >= 0 ? [...enabled.slice(cur + 1), ...enabled.slice(0, cur + 1)] : enabled;
            const hit = ordered.find((opt) => opt.label.toLowerCase().startsWith(needle));
            if (hit && hit.value !== value) {
              event.preventDefault();
              onChange(hit.value);
            }
          }
        }}
      >
        <span className="select-trigger-label">
          {selected?.icon && <Icon name={selected.icon} size={13} className="select-trigger-icon" />}
          <span className="select-trigger-text">{selected?.label ?? placeholder}</span>
        </span>
        <Icon name="chevron" size={12} className={`select-trigger-chevron${open ? " is-open" : ""}`} />
      </button>
      {open && (
        <div
          ref={listRef}
          id={listId}
          role="listbox"
          aria-label={ariaLabel || name || "Options"}
          popover="manual"
          className="menu-panel floating-menu select-menu"
        >
          {options.map((entry, idx) => isGroup(entry) ? (
            <div key={entry.label} role="group" aria-label={entry.label} className="select-group">
              {idx > 0 && <div role="separator" className="menu-separator" />}
              <div className="menu-group-label">{entry.label}</div>
              {entry.options.map(renderOption)}
            </div>
          ) : renderOption(entry))}
        </div>
      )}
    </>
  );
});
