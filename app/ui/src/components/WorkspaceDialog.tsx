// Modal focus and dismissal boundary for desktop creation and settings forms.
// Radix manages the modal scope while the desktop restores its invoking control.
import * as Dialog from "@radix-ui/react-dialog";
import type { ReactNode, RefObject } from "react";

export function WorkspaceDialog({ label, onClose, returnFocus, children }: {
  label: string;
  onClose: () => void;
  returnFocus: RefObject<HTMLElement | null>;
  children: ReactNode;
}) {
  return <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="modal-overlay" />
      <Dialog.Content id="modal-host" className="modal-host" aria-describedby={undefined}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (document.activeElement === document.body && returnFocus.current?.isConnected) {
            returnFocus.current.focus({ preventScroll: true });
          }
        }}>
        <Dialog.Title className="visually-hidden">{label}</Dialog.Title>
        {children}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
