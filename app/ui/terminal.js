// Terminal Side Peek for a Project Bot, Task Worker, or Wake command.
import { onAppearanceChange, resolvedAppearance } from "./appearance.js";
import { liveDot } from "./live-state.js";
import { createChannel, transport } from "./transport.js";
import { restoreDrawerWidth, wireDrawerResize } from "./drawer-resize.js";

const encoder = new TextEncoder();
const DARK = { background: "#111110", foreground: "#F2F0EA", cursor: "#F2F0EA" };
const LIGHT = { background: "#FAF9F5", foreground: "#141413", cursor: "#141413" };
const theme = () => resolvedAppearance() === "light" ? LIGHT : DARK;
const encode = (text) => btoa(Array.from(encoder.encode(text), (byte) => String.fromCharCode(byte)).join(""));
const decode = (text) => Uint8Array.from(atob(text), (ch) => ch.charCodeAt(0));
const element = (name) => document.getElementById(`drawer${name ? `-${name}` : ""}`);
const sameTarget = (left, right) => left && right
  && left.project === right.project && left.bot === right.bot
  && left.worker === right.worker
  && left.wake?.seq === right.wake?.seq && left.wake?.occurrence === right.wake?.occurrence;

export function createTerminalDrawer() {
  return new TerminalDrawer();
}

class TerminalDrawer {
  #drawer = element("");
  #termHost = element("term");
  #actionButton = element("restart");
  #fullButton = element("fullscreen");
  #generation = 0;
  #viewer = null;
  #terminal = null;
  #fitAddon = null;
  #pending = Promise.resolve();
  #timer;
  #target = null;
  #label = "";
  #previousFocus = null;
  #full = false;
  #resizeObserver;

  constructor() {
    element("close").addEventListener("click", () => this.close());
    this.#actionButton.addEventListener("click", () => this.#act());
    this.#fullButton.addEventListener("click", () => this.#setFull(!this.#full));
    this.#drawer.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        this.close();
      }
    });
    window.addEventListener("resize", () => this.#fit());
    document.addEventListener("visibilitychange", () => this.#fit());
    onAppearanceChange(() => { if (this.#terminal) this.#terminal.options.theme = theme(); });
    const resize = element("resize");
    if (resize) wireDrawerResize(this.#drawer, resize, () => this.#fit());
    if (window.ResizeObserver) {
      this.#resizeObserver = new ResizeObserver(() => this.#fit());
      this.#resizeObserver.observe(this.#drawer);
      this.#resizeObserver.observe(this.#termHost);
    }
  }

  get open() { return !this.#drawer.hidden; }

  show(target, label) {
    if (this.open && sameTarget(this.#target, target)) {
      this.close();
      return;
    }
    const previousFocus = this.open && this.#drawer.contains(document.activeElement)
      ? this.#previousFocus : document.activeElement;
    this.#hide(false);
    this.#target = target;
    this.#label = label;
    this.#previousFocus = previousFocus;
    element("title").textContent = label || "Terminal";
    this.#actionButton.hidden = Boolean(target.wake);
    this.#actionButton.textContent = target.worker ? "Stop" : "Fresh restart";
    this.#actionButton.title = target.worker ? "" : "Replaces this session when there is unread work.";
    this.#actionButton.disabled = false;
    restoreDrawerWidth(this.#drawer);
    this.#drawer.hidden = false;
    document.getElementById("app").classList.add("drawer-open");
    element("close").focus({ preventScroll: true });
    this.#status("Connecting…", "connecting");
    this.#feedback("");
    this.#refresh(this.#generation, target);
  }

  close() {
    this.#hide(true);
  }

  #hide(restoreFocus) {
    this.#generation += 1;
    clearTimeout(this.#timer);
    const restoreTarget = this.#drawer.contains(document.activeElement);
    this.#clearViewer();
    this.#drawer.hidden = true;
    this.#target = null;
    this.#label = "";
    document.getElementById("app").classList.remove("drawer-open");
    this.#setFull(false);
    if (restoreFocus && restoreTarget && this.#previousFocus?.isConnected) this.#previousFocus.focus({ preventScroll: true });
    this.#previousFocus = null;
  }

  #setFull(on) {
    this.#full = on;
    document.getElementById("app").classList.toggle("drawer-full", on);
    this.#drawer.classList.toggle("fullscreen", on);
    this.#fullButton.textContent = on ? "Split view" : "Full screen";
    this.#fit();
  }

  async #refresh(generation, target) {
    if (generation !== this.#generation) return;
    try {
      if (!document.hidden) {
        const info = await transport.panelInfo({ ...target, includeContext: true });
        if (generation !== this.#generation) return;
        this.#status(info.live ? info.activity || info.status : "Not running", info.status);
        this.#actionButton.hidden = Boolean(target.wake || (!info.live && (!info.attention || target.worker)));
        const context = element("location");
        if (context) {
          context.textContent = info.directory || "";
          context.hidden = !info.directory;
        }
        this.#feedback(info.attention || (info.live && ["blocked", "error"].includes(info.status)
          ? "Agent is waiting for input in this terminal." : ""));
        if (info.live && !this.#terminal) {
          this.#pending = this.#pending.then(() => this.#attach(generation, target)).catch((error) => {
            if (generation === this.#generation) {
              this.#clearViewer();
              this.#feedback(String(error?.message || error));
            }
          });
          await this.#pending;
        } else if (!info.live) {
          if (this.#terminal) this.#clearViewer();
          if (!this.#termHost.querySelector(".drawer-empty")) {
            const empty = document.createElement("div");
            empty.className = "drawer-empty";
            empty.textContent = target.worker || target.wake
              ? "This terminal is no longer running."
              : "A new session starts when there is a message to handle.";
            this.#termHost.replaceChildren(empty);
          }
        }
      }
    } catch (error) {
      if (generation === this.#generation) this.#feedback(String(error?.message || error));
    } finally {
      if (generation === this.#generation) this.#timer = setTimeout(() => this.#refresh(generation, target), 2500);
    }
  }

  async #attach(generation, target) {
    // requestAnimationFrame never fires once the document is hidden; bound the
    // wait so #pending always settles and later attaches still run.
    await new Promise((resolve) => {
      const timer = setTimeout(resolve, 300);
      requestAnimationFrame(() => { clearTimeout(timer); resolve(); });
    });
    if (generation !== this.#generation) return;
    const terminal = new window.Terminal({ theme: theme(), fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12 });
    const fit = new window.FitAddon.FitAddon();
    terminal.loadAddon(fit);
    this.#termHost.replaceChildren();
    terminal.open(this.#termHost);
    this.#terminal = terminal;
    this.#fitAddon = fit;
    this.#fit();
    const on = createChannel((message) => {
      if (generation !== this.#generation || this.#terminal !== terminal) return;
      if (message.t === "data") terminal.write(decode(message.d));
      if (message.t === "close") {
        this.#clearViewer();
        this.#status(message.reason || "Detached");
      }
    });
    const result = await transport.attachPanel({ ...target, cols: terminal.cols, rows: terminal.rows, on });
    if (generation !== this.#generation || this.#terminal !== terminal) {
      await transport.detachPanel({ session: result.session }).catch(() => {});
      return;
    }
    this.#viewer = result.session;
    terminal.onData((text) => {
      if (this.#viewer === result.session) {
        transport.terminalWrite({ session: result.session, data: encode(text) }).catch((error) => {
          if (this.#viewer === result.session) this.#feedback(String(error?.message || error));
        });
      }
    });
    this.#fit();
  }

  #clearViewer() {
    const session = this.#viewer;
    if (session != null) {
      this.#viewer = null;
      const detached = transport.detachPanel({ session }).catch(() => {});
      this.#pending = Promise.all([this.#pending, detached]);
    }
    this.#terminal?.dispose();
    this.#terminal = null;
    this.#fitAddon = null;
    this.#termHost.replaceChildren();
  }

  #fit() {
    if (!this.open || !this.#terminal || document.hidden) return;
    try {
      this.#fitAddon.fit();
      const { rows, cols } = this.#terminal;
      if (this.#viewer != null) transport.terminalResize({ session: this.#viewer, rows, cols }).catch(() => {});
    } catch {
      // A hidden or detached xterm may not have dimensions.
    }
  }

  async #act() {
    const target = this.#target;
    if (!target) return;
    const generation = this.#generation;
    this.#actionButton.disabled = true;
    try {
      if (target.worker) {
        await transport.workerStop({ worker: target.worker });
        if (generation === this.#generation) this.#feedback("Stop requested.");
      } else {
        await transport.projectRestart({ ...target, confirm: true });
        if (generation === this.#generation) this.show(target, this.#label);
      }
    } catch (error) {
      if (generation === this.#generation) this.#feedback(String(error?.message || error));
    } finally {
      if (generation === this.#generation) this.#actionButton.disabled = false;
    }
  }

  #status(text, state = "") {
    const node = element("status");
    const tone = {
      working: "working", blocked: "needs", error: "needs",
      idle: "ready", done: "ready", connecting: "waking",
    }[state] || "off";
    node.className = `drawer-status state-pill is-compact is-${tone}`;
    node.dataset.state = state;
    node.replaceChildren(liveDot(tone), document.createTextNode(text));
  }

  #feedback(text) {
    const node = element("feedback");
    node.textContent = text;
    node.hidden = !text;
  }
}
