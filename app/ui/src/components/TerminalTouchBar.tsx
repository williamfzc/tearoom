/**
 * Touch-friendly terminal keybar for phones and narrow viewports.
 * Sends control/navigation sequences without stealing focus from xterm.
 */
export interface TouchKey {
  readonly id: string;
  readonly label: string;
  readonly ariaLabel: string;
  readonly data: string;
}

export const TOUCH_TERMINAL_KEYS: readonly TouchKey[] = [
  { id: "esc", label: "Esc", ariaLabel: "Send Escape", data: "\x1b" },
  { id: "tab", label: "Tab", ariaLabel: "Send Tab", data: "\t" },
  { id: "ctrl-c", label: "Ctrl+C", ariaLabel: "Send Ctrl+C", data: "\x03" },
  { id: "up", label: "↑", ariaLabel: "Arrow Up", data: "\x1b[A" },
  { id: "down", label: "↓", ariaLabel: "Arrow Down", data: "\x1b[B" },
  { id: "left", label: "←", ariaLabel: "Arrow Left", data: "\x1b[D" },
  { id: "right", label: "→", ariaLabel: "Arrow Right", data: "\x1b[C" },
  { id: "enter", label: "↵", ariaLabel: "Send Enter", data: "\r" },
];

interface TouchBarProps {
  disabled: boolean;
  onSend(data: string): void;
  onPaste(): void;
}

export function TerminalTouchBar({ disabled, onSend, onPaste }: TouchBarProps) {
  return (
    <div id="drawer-touch-keys" className="drawer-touch-bar" role="toolbar" aria-label="Terminal keys">
      {TOUCH_TERMINAL_KEYS.map((key) => (
        <button
          key={key.id}
          type="button"
          className="drawer-touch-key"
          aria-label={key.ariaLabel}
          disabled={disabled}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onSend(key.data)}
        >
          {key.label}
        </button>
      ))}
      <button
        type="button"
        className="drawer-touch-key"
        aria-label="Paste from clipboard"
        disabled={disabled}
        onMouseDown={(event) => event.preventDefault()}
        onClick={onPaste}
      >
        Paste
      </button>
    </div>
  );
}
