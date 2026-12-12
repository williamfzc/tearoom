// Modal focus, dismissal, and confirmation dialogs for the Outside UI layer.
// Radix manages modal scope and restores focus to the invoking control.
import * as Dialog from "@radix-ui/react-dialog";
import { createContext, useCallback, useContext, useRef, useState, type ReactNode, type RefObject } from "react";
import { Icon } from "./Icon";

export interface ConfirmOptions {
  title: string;
  message?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

type ConfirmFn = (options: ConfirmOptions) => Promise<boolean>;
const ConfirmCtx = createContext<ConfirmFn>(async () => false);

export function useConfirm(): ConfirmFn {
  return useContext(ConfirmCtx);
}

export function ConfirmProvider({ children }: { children: ReactNode }) {
  const [request, setRequest] = useState<ConfirmOptions | null>(null);
  const resolver = useRef<((value: boolean) => void) | null>(null);
  const returnFocus = useRef<HTMLElement | null>(null);

  const settle = useCallback((result: boolean) => {
    const resolve = resolver.current;
    resolver.current = null;
    setRequest(null);
    resolve?.(result);
  }, []);

  const confirm = useCallback<ConfirmFn>((options) => {
    if (resolver.current) resolver.current(false);
    const active = document.activeElement;
    returnFocus.current = active instanceof HTMLElement ? active : null;
    setRequest(options);
    return new Promise<boolean>((resolve) => { resolver.current = resolve; });
  }, []);

  return (
    <ConfirmCtx.Provider value={confirm}>
      {children}
      {request && (
        <Dialog.Root open onOpenChange={(open) => { if (!open) settle(false); }}>
          <Dialog.Portal>
            <Dialog.Overlay className="modal-overlay confirm-overlay" />
            <Dialog.Content className="modal-host confirm-host" aria-describedby={request.message ? "confirm-message" : undefined}
              onCloseAutoFocus={(event) => {
                event.preventDefault();
                if (returnFocus.current?.isConnected) returnFocus.current.focus({ preventScroll: true });
              }}>
              <div className="modal-form confirm-dialog">
                <div className="modal-head">
                  <Dialog.Title asChild><h2>{request.title}</h2></Dialog.Title>
                  <button type="button" className="icon-button" aria-label="Close" onClick={() => settle(false)}>
                    <Icon name="close" size={15} />
                  </button>
                </div>
                {request.message && <p id="confirm-message" className="muted confirm-message">{request.message}</p>}
                <div className="inline-form modal-actions confirm-actions">
                  <button type="button" className="secondary" onClick={() => settle(false)}>
                    {request.cancelLabel || "Cancel"}
                  </button>
                  <button type="button" className={request.danger ? "secondary danger" : "primary"}
                    autoFocus onClick={() => settle(true)}>{request.confirmLabel || "Confirm"}</button>
                </div>
              </div>
            </Dialog.Content>
          </Dialog.Portal>
        </Dialog.Root>
      )}
    </ConfirmCtx.Provider>
  );
}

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
