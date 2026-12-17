/**
 * Pure outside-pointer dismissal rules for desktop overlay sheets in the Outside UI layer.
 * Keeps overlay layering deterministic: popovers -> preview -> terminal drawer -> Task peek.
 */
export const OPEN_POPOVER_SELECTOR = "[data-radix-popper-content-wrapper], .context-menu, .select-menu, .confirm-host, .preview-lightbox";
const OVERLAY_GUARD_SELECTOR = '.floating-menu, .select-menu, .context-menu, .modal-host, .modal-overlay, .confirm-overlay, .preview-lightbox, [role="menu"], [role="listbox"], [data-radix-popper-content-wrapper], .pane-resize, .rail-head-btn, .rail-expand-btn';
export const DRAWER_KEEP_SELECTOR = "#terminal-pane, [data-drawer-trigger], .attachment-thumb-btn, .task-link";
const PEEK_KEEP_SELECTOR = "#side-peek, .task-row, .task-link, .rail-item";

export type OverlayDismissTarget = "none" | "preview" | "drawer" | "task";

export function resolveOutsidePointerDismiss(input: {
  button: number; modalOpen: boolean; popoverOpen: boolean;
  previewOpen: boolean; previewFull: boolean; drawerOpen: boolean; taskOpen: boolean;
  matchesTarget(selector: string): boolean;
}): OverlayDismissTarget {
  if (input.button !== 0 || input.modalOpen || input.popoverOpen || input.matchesTarget(OVERLAY_GUARD_SELECTOR)) return "none";
  if ((input.previewOpen || input.drawerOpen) && !input.previewFull) {
    if (input.matchesTarget(DRAWER_KEEP_SELECTOR)) return "none";
    return input.previewOpen ? "preview" : "drawer";
  }
  if (input.taskOpen && !input.matchesTarget(PEEK_KEEP_SELECTOR)) return "task";
  return "none";
}
