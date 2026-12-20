/**
 * Live terminal drawer for the desktop shell.
 * Owns xterm viewer lifecycle and terminal controls in the Outside UI layer.
 */
import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { activeHostKey, type HostKey } from "../ipc/hosts";
import type { PanelTarget, PanelStatus } from "../ipc/types";
import { transport, type TerminalHandle } from "../ipc/transport";
import { copyText, useContextMenu } from "./ContextMenu";
import { Icon } from "./Icon";
import { TerminalTouchBar } from "./TerminalTouchBar";

export type TerminalDrawerMode = "split" | "full";
export const TERMINAL_DRAWER_MODE_KEY = "tearoom.terminalDrawer.mode.v1";

function drawerStorage(): Storage | null {
  try { return (typeof window !== "undefined" && window.localStorage) || (typeof localStorage !== "undefined" ? localStorage : null); } catch { return null; }
}
export function readTerminalDrawerMode(): TerminalDrawerMode {
  try { return drawerStorage()?.getItem(TERMINAL_DRAWER_MODE_KEY) === "full" ? "full" : "split"; } catch { return "split"; }
}
export function saveTerminalDrawerMode(mode: TerminalDrawerMode): void {
  try { drawerStorage()?.setItem(TERMINAL_DRAWER_MODE_KEY, mode); } catch { /* Preference only. */ }
}

export interface TerminalDrawerHandle {
  readonly open: boolean;
  show(target: PanelTarget, label: string, hostKey?: HostKey): void;
  close(): void;
}

type Session = { target: PanelTarget; label: string; hostKey: HostKey };
type StatusTone = "working" | "needs" | "ready" | "waking" | "off";

const DARK = { background: "#191919", foreground: "#EBEBEB", cursor: "#EBEBEB" };
const LIGHT = { background: "#FFFFFF", foreground: "#262626", cursor: "#262626" };

function terminalTheme() {
  const root = document.documentElement;
  const fallback = root.dataset.appearance === "light" ? LIGHT : DARK;
  const styles = getComputedStyle(root);
  const bg = styles.getPropertyValue("--bg").trim() || fallback.background;
  const ink = styles.getPropertyValue("--ink").trim() || fallback.foreground;
  return { background: bg, foreground: ink, cursor: ink };
}

function sameTarget(l: Session | null, r: PanelTarget, hostKey: HostKey) {
  return Boolean(l && l.hostKey === hostKey && l.target.project === r.project && l.target.task === r.task && l.target.bot === r.bot
    && l.target.worker === r.worker && l.target.wake?.seq === r.wake?.seq && l.target.wake?.occurrence === r.wake?.occurrence);
}
function statusTone(state: string): StatusTone {
  return state === "working" ? "working" : (state === "blocked" || state === "error") ? "needs"
    : (state === "idle" || state === "done") ? "ready" : state === "connecting" ? "waking" : "off";
}
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);

/** Clipboard permission may outlive the terminal that requested it. */
export async function pasteTerminalClipboard(current: () => TerminalHandle | null, readText: () => Promise<string>): Promise<void> {
  const target = current();
  if (!target) return;
  const text = await readText();
  if (text && current() === target) target.write(text);
}

interface DrawerProps { onModeChange?: (mode: "closed" | "split" | "full") => void }
export const TerminalDrawer = forwardRef<TerminalDrawerHandle, DrawerProps>(function TerminalDrawer({ onModeChange }, ref) {
  const [session, setSession] = useState<Session | null>(null);
  const [status, setStatus] = useState({ text: "", state: "" });
  const [feedback, setFeedback] = useState("");
  const [location, setLocation] = useState("");
  const [emptyMessage, setEmptyMessage] = useState("");
  const [stopVisible, setStopVisible] = useState(false);
  const [actionDisabled, setActionDisabled] = useState(false);
  const [attached, setAttached] = useState(false), [full, setFull] = useState(() => readTerminalDrawerMode() === "full");
  const drawerRef = useRef<HTMLElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const targetRef = useRef<PanelTarget | null>(null);
  const sessionRef = useRef<Session | null>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  const generation = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const terminal = useRef<Terminal | null>(null);
  const fitAddon = useRef<FitAddon | null>(null);
  const viewer = useRef<TerminalHandle | null>(null);
  const attaching = useRef<number | null>(null);

  const clearViewer = useCallback(() => {
    const current = viewer.current;
    if (current !== null) { viewer.current = null; current.close(); }
    setAttached(false); terminal.current?.dispose(); terminal.current = null; fitAddon.current = null; hostRef.current?.replaceChildren();
  }, []);

  const fit = useCallback(() => {
    const currentTerminal = terminal.current;
    if (!sessionRef.current || !currentTerminal || document.hidden) return;
    try {
      fitAddon.current?.fit();
      viewer.current?.resize(currentTerminal.cols, currentTerminal.rows);
    } catch {
      // xterm can briefly have no measurable dimensions while the drawer changes layout.
    }
  }, []);

  const hide = useCallback((restoreFocus: boolean) => {
    generation.current += 1;
    attaching.current = null;
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    const restore = Boolean(drawerRef.current?.contains(document.activeElement));
    clearViewer();
    targetRef.current = null;
    sessionRef.current = null;
    setSession(null);
    setLocation("");
    setFeedback("");
    setEmptyMessage("");
    setStopVisible(false);
    if (restoreFocus && restore && previousFocus.current?.isConnected) previousFocus.current.focus({ preventScroll: true });
    previousFocus.current = null;
  }, [clearViewer]);

  const close = useCallback(() => hide(true), [hide]);
  const show = useCallback((target: PanelTarget, label: string, hostKey: HostKey = activeHostKey()) => {
    if (sessionRef.current && sameTarget(sessionRef.current, target, hostKey)) {
      close();
      return;
    }
    const drawer = drawerRef.current;
    const active = document.activeElement;
    const prior = sessionRef.current && drawer?.contains(active)
      ? previousFocus.current : active instanceof HTMLElement ? active : null;
    hide(false);
    const next: Session = { target, label, hostKey };
    targetRef.current = target;
    sessionRef.current = next;
    previousFocus.current = prior;
    generation.current += 1;
    setSession(next);
    setStatus({ text: "Connecting…", state: "connecting" });
    setFeedback("");
    setActionDisabled(false);
    setStopVisible(Boolean(target.worker));
    requestAnimationFrame(() => document.getElementById("drawer-close")?.focus({ preventScroll: true }));
  }, [close, hide]);

  useImperativeHandle(ref, () => ({ get open() { return sessionRef.current !== null; }, show, close }), [close, show]);
  useLayoutEffect(() => { onModeChange?.(session ? full ? "full" : "split" : "closed"); }, [session, full, onModeChange]);
  const setFullScreen = useCallback((next: boolean) => { setFull(next); saveTerminalDrawerMode(next ? "full" : "split"); fit(); }, [fit]);

  const attach = useCallback(async (run: number, target: PanelTarget, hostKey: HostKey) => {
    await new Promise<void>((resolve) => {
      const bound = setTimeout(resolve, 300);
      requestAnimationFrame(() => { clearTimeout(bound); resolve(); });
    });
    if (run !== generation.current || !hostRef.current) return;
    const instance = new Terminal({ theme: terminalTheme(), fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12 });
    const addon = new FitAddon();
    instance.loadAddon(addon);
    hostRef.current.replaceChildren();
    instance.open(hostRef.current);
    terminal.current = instance;
    fitAddon.current = addon;
    fitAddon.current.fit();
    const handle = await transport.openTerminal(target, instance.cols, instance.rows, {
      onData: (bytes) => { if (run === generation.current && terminal.current === instance) instance.write(bytes); },
      onClose: (reason) => {
        if (run !== generation.current || terminal.current !== instance) return;
        clearViewer();
        setStatus({ text: reason || "Detached", state: "" });
      },
      onError: (msg) => { if (run === generation.current && terminal.current === instance) setFeedback(msg); },
    }, hostKey);
    if (run !== generation.current || terminal.current !== instance) { handle.close(); return; }
    viewer.current = handle;
    setAttached(true);
    instance.onData((text) => { if (viewer.current === handle) handle.write(text); });
    fit();
  }, [clearViewer, fit]);

  const refresh = useCallback(async (run: number, target: PanelTarget, hostKey: HostKey) => {
    if (run !== generation.current) return;
    try {
      if (!document.hidden) {
        const info: PanelStatus = await transport.panelInfo({ ...target, includeContext: true }, hostKey);
        if (run !== generation.current) return;
        setStatus({ text: info.live ? info.activity || info.status : "Not running", state: info.status });
        setStopVisible(Boolean(target.worker && info.live));
        setLocation(info.directory || "");
        setFeedback(info.attention || (info.live && ["blocked", "error"].includes(info.status)
          ? "Agent is waiting for input in this terminal." : ""));
        if (info.live) setEmptyMessage("");
        if (info.live && !terminal.current && attaching.current !== run) {
          attaching.current = run;
          try {
            await attach(run, target, hostKey);
          } catch (error: unknown) {
            if (run === generation.current) { clearViewer(); setFeedback(errorText(error)); }
          } finally {
            if (attaching.current === run) attaching.current = null;
          }
        } else if (!info.live) {
          if (terminal.current) clearViewer();
          setEmptyMessage(target.worker || target.wake
            ? "This terminal is no longer running."
            : "A new session starts when there is a message to handle.");
        }
      }
    } catch (error) {
      if (run === generation.current) setFeedback(errorText(error));
    } finally {
      if (run === generation.current) timer.current = setTimeout(() => void refresh(run, target, hostKey), 2500);
    }
  }, [attach, clearViewer]);

  useEffect(() => {
    if (!session) return;
    const run = generation.current;
    void refresh(run, session.target, session.hostKey);
    return () => { if (timer.current) clearTimeout(timer.current); timer.current = null; };
  }, [refresh, session]);
  useEffect(() => {
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    if (drawerRef.current) observer?.observe(drawerRef.current);
    if (hostRef.current) observer?.observe(hostRef.current);
    const appearance = new MutationObserver(() => { if (terminal.current) terminal.current.options.theme = terminalTheme(); });
    appearance.observe(document.documentElement, { attributes: true, attributeFilter: ["data-appearance", "data-theme", "style"] });
    const onVisibility = () => { viewer.current?.focus(!document.hidden); if (!document.hidden) fit(); };
    window.addEventListener("resize", fit); window.visualViewport?.addEventListener("resize", fit); document.addEventListener("visibilitychange", onVisibility);
    return () => {
      observer?.disconnect(); appearance.disconnect();
      window.removeEventListener("resize", fit); window.visualViewport?.removeEventListener("resize", fit); document.removeEventListener("visibilitychange", onVisibility);
      if (timer.current) clearTimeout(timer.current); clearViewer();
    };
  }, [clearViewer, fit]);
  useEffect(() => {
    const drawer = drawerRef.current;
    if (!drawer) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      if (event.target instanceof Element && event.target.closest(".xterm-helper-textarea")) return;
      event.preventDefault();
      close();
    };
    drawer.addEventListener("keydown", onKeyDown);
    return () => drawer.removeEventListener("keydown", onKeyDown);
  }, [close]);

  const stop = async () => {
    const target = targetRef.current;
    if (!target?.worker) return;
    const run = generation.current;
    setActionDisabled(true);
    try {
      await transport.forHost(sessionRef.current?.hostKey ?? "local").workerStop({ worker: target.worker });
      if (run === generation.current) setFeedback("Stop requested.");
    } catch (error) {
      if (run === generation.current) setFeedback(errorText(error));
    } finally {
      if (run === generation.current) setActionDisabled(false);
    }
  };

  const pasteClipboard = useCallback(async () => {
    try { await pasteTerminalClipboard(() => viewer.current, () => navigator.clipboard.readText()); } catch { /* clipboard unavailable */ }
  }, []);
  const openMenu = useContextMenu();
  const tone = statusTone(status.state);
  return (
    <aside id="drawer" ref={drawerRef} className={`drawer${full ? " fullscreen" : ""}`} aria-label="Live terminal" hidden={!session}>
      <header className="drawer-head" data-tauri-drag-region="deep">
        <button id="drawer-close" className="drawer-close" type="button" aria-label="Close terminal" onClick={close}><Icon name="close" size={15} /></button>
        <button id="drawer-fullscreen" className="icon-button" type="button" aria-label={full ? "Exit full screen" : "Full screen"} title={full ? "Exit full screen" : "Full screen"} onClick={() => setFullScreen(!full)}><Icon name={full ? "collapse" : "expand"} size={15} /></button>
        <span id="drawer-title" className="drawer-name">{session?.label || "Terminal"}</span>
        <span id="drawer-status" className={`drawer-status state-pill is-compact is-${tone}`} data-state={status.state} role="status">
          <span className={`live-dot is-${tone}`} aria-hidden="true" />{status.text}
        </span>
        {stopVisible && <button id="drawer-stop" className="drawer-action" type="button" disabled={actionDisabled} title="Stop this Worker" onClick={() => void stop()}>Stop</button>}
      </header>
      <div id="drawer-location" className="drawer-context" hidden={!location}>{location}</div>
      <div id="drawer-feedback" className="drawer-feedback" role="status" hidden={!feedback}>{feedback}</div>
      <div id="drawer-term" className="drawer-term" onContextMenu={(event) => openMenu(event, [
        { label: "Copy", disabled: !terminal.current?.hasSelection(), action: () => copyText(terminal.current?.getSelection() ?? "") },
        { label: "Paste", disabled: !viewer.current, action: pasteClipboard },
        { kind: "separator" },
        { label: "Clear", disabled: !terminal.current, action: () => terminal.current?.clear() },
        { label: "Close terminal", action: close },
      ])}>
        <div className="drawer-terminal" ref={hostRef} />
        {emptyMessage ? <div className="drawer-empty">{emptyMessage}</div>
          : status.state === "connecting" && <div className="drawer-empty"><span className="inline-loading"><Icon name="spinner" size={14} className="spin-icon" />Connecting to terminal…</span></div>}
      </div>
      {!emptyMessage && <TerminalTouchBar disabled={!attached} onSend={(data) => { viewer.current?.write(data); terminal.current?.focus(); }} onPaste={pasteClipboard} />}
    </aside>
  );
});
