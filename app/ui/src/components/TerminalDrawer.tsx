/**
 * Live terminal drawer for the desktop shell.
 * Owns xterm viewer lifecycle and terminal controls in the Outside UI layer.
 */
import { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import type { PanelTarget, PanelStatus, TerminalEvent } from "../ipc/types";
import { createChannel, transport } from "../ipc/transport";

export interface TerminalDrawerHandle {
  readonly open: boolean;
  show(target: PanelTarget, label: string): void;
  close(): void;
}

type Session = { target: PanelTarget; label: string };
type StatusTone = "working" | "needs" | "ready" | "waking" | "off";

const DARK = { background: "#111110", foreground: "#F2F0EA", cursor: "#F2F0EA" };
const LIGHT = { background: "#FAF9F5", foreground: "#141413", cursor: "#141413" };
const encode = (text: string) => btoa(Array.from(new TextEncoder().encode(text), (byte) => String.fromCharCode(byte)).join(""));
const decode = (text: string) => Uint8Array.from(atob(text), (ch) => ch.charCodeAt(0));

function sameTarget(left: PanelTarget | null, right: PanelTarget) {
  return Boolean(left && left.project === right.project && left.task === right.task && left.bot === right.bot
    && left.worker === right.worker && left.wake?.seq === right.wake?.seq && left.wake?.occurrence === right.wake?.occurrence);
}

function statusTone(state: string): StatusTone {
  if (state === "working") return "working";
  if (state === "blocked" || state === "error") return "needs";
  if (state === "idle" || state === "done") return "ready";
  if (state === "connecting") return "waking";
  return "off";
}

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

interface DrawerProps { onModeChange?: (mode: "closed" | "split" | "full") => void }
export const TerminalDrawer = forwardRef<TerminalDrawerHandle, DrawerProps>(function TerminalDrawer({ onModeChange }, ref) {
  const [session, setSession] = useState<Session | null>(null);
  const [status, setStatus] = useState({ text: "", state: "" });
  const [feedback, setFeedback] = useState("");
  const [location, setLocation] = useState("");
  const [emptyMessage, setEmptyMessage] = useState("");
  const [actionHidden, setActionHidden] = useState(false);
  const [actionDisabled, setActionDisabled] = useState(false);
  const [full, setFull] = useState(false);
  const drawerRef = useRef<HTMLElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const targetRef = useRef<PanelTarget | null>(null);
  const sessionRef = useRef<Session | null>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  const generation = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const terminal = useRef<Terminal | null>(null);
  const fitAddon = useRef<FitAddon | null>(null);
  const viewer = useRef<number | null>(null);
  const pending = useRef<Promise<unknown>>(Promise.resolve());
  const actionRef = useRef<HTMLButtonElement>(null);

  const clearViewer = useCallback(() => {
    const attached = viewer.current;
    if (attached !== null) {
      viewer.current = null;
      const detached = transport.detachPanel({ session: attached }).catch(() => undefined);
      pending.current = Promise.all([pending.current, detached]);
    }
    terminal.current?.dispose();
    terminal.current = null;
    fitAddon.current = null;
    hostRef.current?.replaceChildren();
  }, []);

  const fit = useCallback(() => {
    const currentTerminal = terminal.current;
    if (!sessionRef.current || !currentTerminal || document.hidden) return;
    try {
      fitAddon.current?.fit();
      const attached = viewer.current;
      if (attached !== null) {
        transport.terminalResize({ session: attached, rows: currentTerminal.rows, cols: currentTerminal.cols }).catch(() => undefined);
      }
    } catch {
      // xterm can briefly have no measurable dimensions while the drawer changes layout.
    }
  }, []);

  const hide = useCallback((restoreFocus: boolean) => {
    generation.current += 1;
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
    setFull(false);
    if (restoreFocus && restore && previousFocus.current?.isConnected) previousFocus.current.focus({ preventScroll: true });
    previousFocus.current = null;
  }, [clearViewer]);

  const close = useCallback(() => hide(true), [hide]);
  const show = useCallback((target: PanelTarget, label: string, reopen = false) => {
    if (!reopen && sessionRef.current && sameTarget(targetRef.current, target)) {
      close();
      return;
    }
    const drawer = drawerRef.current;
    const active = document.activeElement;
    const prior = sessionRef.current && drawer?.contains(active)
      ? previousFocus.current : active instanceof HTMLElement ? active : null;
    hide(false);
    const next = { target, label };
    targetRef.current = target;
    sessionRef.current = next;
    previousFocus.current = prior;
    generation.current += 1;
    setSession(next);
    setStatus({ text: "Connecting…", state: "connecting" });
    setFeedback("");
    setActionDisabled(false);
    setActionHidden(Boolean(target.wake));
    requestAnimationFrame(() => document.getElementById("drawer-close")?.focus({ preventScroll: true }));
  }, [close, hide]);

  useImperativeHandle(ref, () => ({
    get open() { return sessionRef.current !== null; },
    show,
    close,
  }), [close, show]);

  useLayoutEffect(() => { onModeChange?.(session ? full ? "full" : "split" : "closed"); }, [session, full, onModeChange]);

  const setFullScreen = useCallback((next: boolean) => {
    setFull(next);
    fit();
  }, [fit]);

  const attach = useCallback(async (run: number, target: PanelTarget) => {
    await new Promise<void>((resolve) => {
      const bound = setTimeout(resolve, 300);
      requestAnimationFrame(() => { clearTimeout(bound); resolve(); });
    });
    if (run !== generation.current || !hostRef.current) return;
    const root = document.documentElement;
    const colors = root.dataset.appearance === "light" ? LIGHT : DARK;
    const instance = new Terminal({ theme: colors, fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12 });
    const addon = new FitAddon();
    instance.loadAddon(addon);
    hostRef.current.replaceChildren();
    instance.open(hostRef.current);
    terminal.current = instance;
    fitAddon.current = addon;
    fitAddon.current.fit();
    const on = createChannel<TerminalEvent>((message) => {
      if (run !== generation.current || terminal.current !== instance) return;
      if (message.t === "data" && message.d) instance.write(decode(message.d));
      if (message.t === "close") {
        clearViewer();
        setStatus({ text: message.reason || "Detached", state: "" });
      }
    });
    const result = await transport.attachPanel({ ...target, cols: instance.cols, rows: instance.rows, on });
    if (run !== generation.current || terminal.current !== instance) {
      await transport.detachPanel({ session: result.session }).catch(() => undefined);
      return;
    }
    viewer.current = result.session;
    instance.onData((text) => {
      if (viewer.current !== result.session) return;
      transport.terminalWrite({ session: result.session, data: encode(text) }).catch((error: unknown) => {
        if (viewer.current === result.session) setFeedback(errorText(error));
      });
    });
    fit();
  }, [clearViewer, fit]);

  const refresh = useCallback(async (run: number, target: PanelTarget) => {
    if (run !== generation.current) return;
    try {
      if (!document.hidden) {
        const info: PanelStatus = await transport.panelInfo({ ...target, includeContext: true });
        if (run !== generation.current) return;
        setStatus({ text: info.live ? info.activity || info.status : "Not running", state: info.status });
        setActionHidden(Boolean(target.wake || (!info.live && (!info.attention || target.worker))));
        setLocation(info.directory || "");
        setFeedback(info.attention || (info.live && ["blocked", "error"].includes(info.status)
          ? "Agent is waiting for input in this terminal." : ""));
        if (info.live && !terminal.current) {
          pending.current = pending.current.then(() => attach(run, target)).catch((error: unknown) => {
            if (run === generation.current) {
              clearViewer();
              setFeedback(errorText(error));
            }
          });
          await pending.current;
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
      if (run === generation.current) timer.current = setTimeout(() => void refresh(run, target), 2500);
    }
  }, [attach, clearViewer]);

  useEffect(() => {
    if (!session) return;
    const run = generation.current;
    void refresh(run, session.target);
    return () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
    };
  }, [refresh, session]);
  useEffect(() => {
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    if (drawerRef.current) observer?.observe(drawerRef.current);
    if (hostRef.current) observer?.observe(hostRef.current);
    const appearance = new MutationObserver(() => {
      const current = terminal.current;
      if (current) current.options.theme = document.documentElement.dataset.appearance === "light" ? LIGHT : DARK;
    });
    appearance.observe(document.documentElement, { attributes: true, attributeFilter: ["data-appearance"] });
    window.addEventListener("resize", fit);
    document.addEventListener("visibilitychange", fit);
    return () => {
      observer?.disconnect();
      appearance.disconnect();
      window.removeEventListener("resize", fit);
      document.removeEventListener("visibilitychange", fit);
      if (timer.current) clearTimeout(timer.current);
      clearViewer();
    };
  }, [clearViewer, fit]);
  useEffect(() => {
    const drawer = drawerRef.current;
    if (!drawer) return;
    const onKeyDown = (event: KeyboardEvent) => { if (event.key === "Escape") { event.stopPropagation(); close(); } };
    drawer.addEventListener("keydown", onKeyDown);
    return () => drawer.removeEventListener("keydown", onKeyDown);
  }, [close]);

  const act = async () => {
    const target = targetRef.current;
    const current = sessionRef.current;
    if (!target || !current) return;
    const run = generation.current;
    setActionDisabled(true);
    try {
      if (target.worker) {
        await transport.workerStop({ worker: target.worker });
        if (run === generation.current) setFeedback("Stop requested.");
      } else if (target.task && target.bot) {
        await transport.taskBotRestart({ task: target.task, bot: target.bot, confirm: true });
        if (run === generation.current) show(target, current.label, true);
      } else if (target.project && target.bot) {
        await transport.projectRestart({ project: target.project, bot: target.bot, confirm: true });
        if (run === generation.current) show(target, current.label, true);
      }
    } catch (error) {
      if (run === generation.current) setFeedback(errorText(error));
    } finally {
      if (run === generation.current) setActionDisabled(false);
    }
  };

  const tone = statusTone(status.state);
  return (
    <aside id="drawer" ref={drawerRef} className={`drawer${full ? " fullscreen" : ""}`} aria-label="Live terminal" hidden={!session}>
      <header className="drawer-head" data-tauri-drag-region="deep">
        <span id="drawer-title" className="drawer-name">{session?.label || "Terminal"}</span>
        <span id="drawer-status" className={`drawer-status state-pill is-compact is-${tone}`} data-state={status.state} role="status">
          <span className={`live-dot is-${tone}`} aria-hidden="true" />{status.text}
        </span>
        <button id="drawer-fullscreen" className="drawer-action" type="button" onClick={() => setFullScreen(!full)}>{full ? "Split view" : "Full screen"}</button>
        <button ref={actionRef} id="drawer-restart" className="drawer-action" type="button" hidden={actionHidden} disabled={actionDisabled} title={session?.target.worker ? "" : "Replaces this session when there is unread work."} onClick={() => void act()}>{session?.target.worker ? "Stop" : "Fresh restart"}</button>
        <button id="drawer-close" className="drawer-close" type="button" aria-label="Close terminal" onClick={close}>×</button>
      </header>
      <div id="drawer-location" className="drawer-context" hidden={!location}>{location}</div>
      <div id="drawer-feedback" className="drawer-feedback" role="status" hidden={!feedback}>{feedback}</div>
      <div id="drawer-term" className="drawer-term">
        <div className="drawer-terminal" ref={hostRef} />
        {emptyMessage && <div className="drawer-empty">{emptyMessage}</div>}
      </div>
    </aside>
  );
});
