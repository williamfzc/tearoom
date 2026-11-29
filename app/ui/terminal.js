// The role-panel drawer: one inline terminal attached to a role's hc panel.
// The framed stream carries first paint and live PTY bytes; drawer-resize.js
// owns the drag edge.

import { element, renderDeliveryGuidance, roleActivity } from "./ui.js";
import { wireDrawerResize, restoreDrawerWidth } from "./drawer-resize.js";
import { transport } from "./transport.js";
const encoder = new TextEncoder();
const DARK = { background: "#0c0c0d", foreground: "#f5f5f7", cursor: "#f5f5f7" };
const LIGHT = { background: "#ffffff", foreground: "#111111", cursor: "#111111" };
function toBase64(text) {
  let string = "";
  for (const byte of encoder.encode(text)) string += String.fromCharCode(byte);
  return btoa(string);
}
export class TerminalDrawer {
  constructor(els) {
    this.els = els;
    // Opening, closing, or resizing the drawer rewraps the chat column; the
    // drawer keeps the reader's place in the message list it is handed.
    this.chat = els.chat || null;
    this.session = null;
    this.term = null;
    this.fit = null;
    this.generation = 0;
    this.timer = null;
    this.attaching = Promise.resolve();
    this.previousFocus = null;
    this.deliveryUncertain = false;
    this.context = null; this.contextText = null; this.roles = [];
    this.els.close.addEventListener("click", () => this.close());
    this.els.drawer.addEventListener("keydown", (e) => { if (e.key === "Escape" && !this.els.term.contains(e.target)) this.close(); });
    window.addEventListener("resize", () => this.#fit());
    window.addEventListener("focus", () => this.#refreshVisible());
    document.addEventListener("visibilitychange", () => this.#refreshVisible());
    wireDrawerResize(els.drawer, els.resize, () => {
      this.#keepChatPlace();
      this.#fit();
    });
  }

  // Without a role the anchor reports where the reader was in the messages.
  #keepChatPlace() {
    const list = this.chat;
    if (!list) return;
    const anchor = {
      atBottom: list.scrollHeight - list.scrollTop - list.clientHeight < 90,
      top: list.scrollTop,
    };
    requestAnimationFrame(() => {
      if (anchor.atBottom) list.scrollTop = list.scrollHeight;
      else list.scrollTop = anchor.top;
    });
  }

  get open() {
    return !this.els.drawer.hidden;
  }
  status(text, state = "") {
    this.els.status.textContent = text || "";
    if (state) this.els.status.dataset.state = state;
    else delete this.els.status.dataset.state;
  }

  #feedback(text) {
    delete this.els.feedback.dataset.guidance;
    if (this.els.feedback.textContent === text && this.els.feedback.hidden === !text) return;
    this.els.feedback.textContent = text;
    this.els.feedback.hidden = !text;
  }

  // The panel's context as label/value lines under the tabs. The directory
  // keeps its full path in the value's title; the visible one shortens the
  // home prefix the way a shell would.
  #renderContext(info) {
    const rows = [];
    if (info.directory) rows.push(["Directory", this.#shortHome(info.directory), info.directory]);
    if (info.branch) rows.push(["Branch", info.branch]);
    if (info.model) rows.push(["Model", info.model]);
    const text = rows.map(([label, value]) => `${label}\n${value}`).join("\n");
    if (text === this.contextText) return;
    this.contextText = text;
    this.els.location.replaceChildren(...rows.map(([label, value, full]) => {
      const row = element("div", "drawer-context-row");
      row.append(element("span", "ctx-label", label));
      const valueNode = element("span", "ctx-value", value);
      if (full && full !== value) valueNode.title = full;
      row.append(valueNode);
      return row;
    }));
    this.els.location.hidden = !rows.length;
  }

  #shortHome(path) {
    return path.replace(/^\/Users\/[^/]+/, "~");
  }

  async show(root, room, role, roles = this.roles, catalog = false) {
    const switchingFocus = this.open && this.els.roles?.contains(document.activeElement) ? document.activeElement : null;
    this.close();
    const generation = this.generation;
    this.previousFocus = switchingFocus || document.activeElement;
    this.context = { root, room, role, catalog };
    this.roles = [...new Set([...(Array.isArray(roles) ? roles : []), role])];
    this.#keepChatPlace();
    this.#renderChrome(role, this.roles);
    this.els.location.hidden = true;
    restoreDrawerWidth(this.els.drawer);
    this.els.drawer.hidden = false;
    const focusTarget = switchingFocus ? [...(this.els.roles?.children || [])].find((button) => button.dataset.role === role) : null;
    (focusTarget || this.els.close).focus({ preventScroll: true });
    this.status("Connecting…");
    this.#feedback("Checking for a live terminal…");
    const refresh = async () => {
      try {
        const info = await transport.panelInfo({ root, room, role, includeContext: true });
        if (generation !== this.generation) return;
        const state = info.live ? (typeof info.status === "string" ? info.status : info.status?.state)
          : (info.deliveryState === "unknown" || info.launchError ? "blocked"
            : (info.deliveryState === "pending" || info.deliveryState === "submitting" ? "starting" : ""));
        this.status(roleActivity(info), info.deliveryState === "unknown" ? "blocked" : state || "");
        this.#renderContext(info);
        const uncertain = renderDeliveryGuidance(this.els.feedback, info, this.context);
        const wasUncertain = this.deliveryUncertain;
        this.deliveryUncertain = uncertain;
        if (!uncertain && wasUncertain) this.#feedback("");
        if (info.live && !this.term) {
          if (!uncertain) this.#feedback("Waiting for terminal output…");
          const attaching = this.#start(root, room, role, generation);
          this.attaching = attaching.catch(() => {
            if (generation === this.generation && !this.deliveryUncertain) this.#feedback("Could not connect to the terminal.");
          });
          await this.attaching;
        } else if (!info.live && !this.term && !uncertain) {
          const starting = info.deliveryState === "pending" || info.deliveryState === "submitting";
          this.#feedback(info.launchError || (starting
            ? "Starting terminal for the queued assignment…" : "Use @ in the Room to request work from this role."));
        }
      } catch {
        if (generation === this.generation) {
          this.status("Status unavailable");
          if (!this.term) this.#feedback("Could not check for a live terminal.");
        }
      }
      if (generation === this.generation) this.timer = setTimeout(refresh, 2500);
    };
    await refresh();
  }
  updateRoles(roles) {
    const next = [...new Set(Array.isArray(roles) ? roles : [])];
    if (this.open && this.context && !next.includes(this.context.role)) { this.close(); return; }
    this.roles = next;
    if (this.open && this.context) this.#renderChrome(this.context.role, this.roles);
  }
  async #start(root, room, role, generation) {
    await this.attaching;
    if (generation !== this.generation) return;
    const theme = window.matchMedia("(prefers-color-scheme: light)").matches
      ? LIGHT
      : DARK;
    this.term = new window.Terminal({ theme, fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12 });
    this.fit = new window.FitAddon.FitAddon();
    this.term.loadAddon(this.fit);
    this.term.open(this.els.term);
    this.term.onRender(() => {
      if (generation !== this.generation || this.deliveryUncertain || this.els.feedback.hidden) return;
      const view = this.term.buffer.active;
      for (let row = 0; row < this.term.rows; row += 1) {
        if (view.getLine(view.viewportY + row)?.translateToString(true).trim()) {
          this.#feedback("");
          return;
        }
      }
    });
    this.fit.fit();

    let result;
    try {
      result = await transport.attachPanel({
        root,
        room,
        role,
        cols: this.term.cols,
        rows: this.term.rows,
        onData: (message) => {
          if (generation !== this.generation) return;
          const raw = atob(message.d);
          const bytes = new Uint8Array(raw.length);
          for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
          this.term?.write(bytes);
        },
        onClose: (message) => {
          if (generation !== this.generation) return;
          this.session = null;
          this.term?.dispose();
          this.term = null;
          this.els.term.replaceChildren();
          this.status(message.reason ? `panel ended: ${message.reason}` : "detached");
          this.#feedback("The terminal disconnected.");
        },
      });
    } catch (error) {
      if (generation === this.generation) {
        this.term?.dispose();
        this.term = null;
        this.els.term.replaceChildren();
      }
      throw error;
    }
    if (generation !== this.generation || !this.term) {
      await transport.detachPanel({ session: result.session }).catch(() => {});
      return;
    }
    this.session = result.session;

    this.term.onData((data) => {
      if (this.session == null) return;
      transport.terminalWrite({ session: this.session, data: toBase64(data) }).catch(() => {});
    });
    this.#syncSize();
    if (document.activeElement === this.els.close) this.term.focus();
    this.#fit();
  }

  #fit() {
    if (!this.open || !this.term || !this.fit) return;
    try {
      const buffer = this.term.buffer.active;
      const viewportY = buffer.viewportY;
      const atBottom = viewportY >= buffer.length - this.term.rows;
      const before = `${this.term.cols}x${this.term.rows}`;
      this.fit.fit();
      if (`${this.term.cols}x${this.term.rows}` !== before) this.#syncSize();
      if (!atBottom && this.term.buffer.active.viewportY !== viewportY) {
        this.term.scrollToLine(
          Math.min(viewportY, this.term.buffer.active.length - 1),
        );
      }
    } catch {
    }
  }

  #refreshVisible() {
    if (document.hidden || !this.open || !this.term) return;
    this.#fit();
    this.term.refresh(0, this.term.rows - 1);
  }

  #syncSize() {
    if (this.session == null || !this.term) return;
    transport.terminalResize({
      session: this.session,
      cols: this.term.cols,
      rows: this.term.rows,
    }).catch(() => {});
  }

  #renderChrome(role, roles = []) {
    const tabs = this.els.roles;
    if (!tabs) return;
    const focusedRole = tabs.contains(document.activeElement) ? document.activeElement.dataset.role : null;
    const makeTab = (candidate) => {
      const button = document.createElement("button");
      Object.assign(button, { type: "button", className: "drawer-role", textContent: `@${candidate}` });
      button.dataset.role = candidate;
      button.setAttribute("aria-label", `Show @${candidate}'s terminal`);
      button.setAttribute("aria-pressed", String(candidate === role));
      button.addEventListener("click", () => this.context && this.show(this.context.root, this.context.room, candidate, this.roles, this.context.catalog));
      return button;
    };
    tabs.replaceChildren(...roles.map(makeTab));
    tabs.hidden = !roles.length;
    if (focusedRole) [...tabs.children].find((button) => button.dataset.role === focusedRole)?.focus();
  }

  close() {
    this.generation += 1;
    clearTimeout(this.timer);
    if (this.open) this.#keepChatPlace();
    const restoreFocus = this.els.drawer.contains(document.activeElement);
    if (this.session != null) {
      const detached = transport.detachPanel({ session: this.session }).catch(() => {});
      this.attaching = Promise.all([this.attaching, detached]);
    }
    this.session = null;
    this.term?.dispose();
    this.term = null;
    this.els.term.replaceChildren();
    this.els.drawer.hidden = true;
    this.context = null;
    this.deliveryUncertain = false;
    if (restoreFocus && this.previousFocus?.isConnected) this.previousFocus.focus({ preventScroll: true });
    this.previousFocus = null;
  }
}
export function createTerminalDrawer(chat = null) {
  const ids = ["drawer", "drawer-resize", "drawer-roles", "drawer-status", "drawer-close", "drawer-feedback", "drawer-term", "drawer-context"], [drawer, resize, roles, status, close, feedback, term, location] = ids.map((id) => document.getElementById(id));
  return new TerminalDrawer({ drawer, resize, roles, status, close, feedback, term, location, chat });
}
