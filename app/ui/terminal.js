// Live Bot-panel drawer over framed terminal.attach.
import { createChannel, transport } from "./transport.js";
import { avatarFill, deliveryGuidance, element, roleActivity } from "./ui.js";
import { wireDrawerResize, restoreDrawerWidth } from "./drawer-resize.js";

const encoder = new TextEncoder();
const DARK = { background: "#111110", foreground: "#F2F0EA", cursor: "#F2F0EA" };
const LIGHT = { background: "#FAF9F5", foreground: "#141413", cursor: "#141413" };

function toBase64(text) {
  let string = "";
  for (const byte of encoder.encode(text)) string += String.fromCharCode(byte);
  return btoa(string);
}

export class TerminalDrawer {
  constructor(els) {
    this.els = els;
    this.session = null;
    this.term = null;
    this.fit = null;
    this.generation = 0;
    this.timer = null;
    this.attaching = Promise.resolve();
    this.previousFocus = null;
    this.deliveryUncertain = false;
    this.context = null;
    this.contextText = null;
    this.bots = [];
    this.full = false;

    this.els.close.addEventListener("click", () => this.close());
    this.els.full?.addEventListener("click", () => this.setFullScreen(!this.full));
    this.els.restart?.addEventListener("click", () => this.#freshRestart());
    this.els.drawer.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !this.els.term.contains(e.target)) { e.stopPropagation(); this.close(); }
    });
    window.addEventListener("resize", () => this.#fit());
    window.addEventListener("focus", () => this.#refreshVisible());
    document.addEventListener("visibilitychange", () => this.#refreshVisible());
    window.matchMedia("(prefers-color-scheme: light)").addEventListener("change", (e) => {
      if (this.term) this.term.options.theme = e.matches ? LIGHT : DARK;
    });
    wireDrawerResize(els.drawer, els.resize, () => this.#fit());
  }

  get open() { return !this.els.drawer.hidden; }

  /// Full screen keeps the same attached session; only the layout changes.
  setFullScreen(on) {
    this.full = on;
    document.getElementById("app")?.classList.toggle("drawer-full", on);
    if (this.els.full) this.els.full.textContent = on ? "Split view" : "Full screen";
    this.#fit();
  }

  status(text, state = "") {
    this.els.status.textContent = text || "";
    if (state) this.els.status.dataset.state = state;
    else delete this.els.status.dataset.state;
  }

  #feedback(text) {
    if (this.els.feedback.textContent === text && this.els.feedback.hidden === !text) return;
    this.els.feedback.textContent = text;
    this.els.feedback.hidden = !text;
  }

  #renderContext(info) {
    const rows = [];
    if (info.directory) rows.push(["Directory", info.directory.replace(/^\/Users\/[^/]+/, "~"), info.directory]);
    if (info.branch) rows.push(["Branch", info.branch]);
    if (Array.isArray(info.command) && info.command.length) rows.push(["Command", info.command.join(" ")]);
    const text = rows.map(([l, v]) => `${l}\n${v}`).join("\n");
    if (text === this.contextText) return;
    this.contextText = text;
    this.els.location.replaceChildren(...rows.map(([label, value, full]) => {
      const row = element("div", "drawer-context-row");
      const val = element("span", "ctx-value", value);
      if (full && full !== value) val.title = full;
      row.append(element("span", "ctx-label", label), val);
      return row;
    }));
    this.els.location.hidden = !rows.length;
  }

  async show(room, botId, bots = this.bots) {
    const switchBtn = this.open && this.els.bots?.contains(document.activeElement) ? document.activeElement : null;
    this.close();
    const generation = this.generation;
    this.previousFocus = switchBtn || document.activeElement;
    this.context = { room, bot: botId };
    this.bots = Array.isArray(bots) && bots.length ? bots : [{ id: botId, name: botId }];
    this.#renderChrome(botId, this.bots);
    this.els.location.hidden = true;
    restoreDrawerWidth(this.els.drawer);
    this.els.drawer.hidden = false;
    document.getElementById("app")?.classList.add("drawer-open");
    this.els.close.focus({ preventScroll: true });
    this.status("Connecting…");
    this.#feedback("Checking for a live terminal…");

    const refresh = async () => {
      try {
        const info = await transport.panelInfo({ room, bot: botId, includeContext: true });
        if (generation !== this.generation) return;
        const state = info.live ? info.status
          : (info.deliveryState === "unknown" || info.launchError ? "blocked"
            : (info.deliveryState === "pending" || info.deliveryState === "submitting" ? "starting" : ""));
        this.status(roleActivity(info), info.deliveryState === "unknown" ? "blocked" : state || "");
        this.#renderContext(info);
        const guidance = deliveryGuidance(info);
        const uncertain = Boolean(guidance);
        if (uncertain) this.#feedback(guidance);
        else if (this.deliveryUncertain) this.#feedback("");
        this.deliveryUncertain = uncertain;
        if (!uncertain && !info.live) {
          const name = this.bots.find((b) => b.id === botId)?.name || botId;
          this.#feedback(info.launchError || (info.deliveryState === "pending" || info.deliveryState === "submitting"
            ? "Starting terminal for queued wake…"
            : `Not running (normal between tasks). Tearoom does not restore sessions: send a message to @${name} in the Room to start a fresh process that reads its Records and files.`));
        } else if (!uncertain && info.live && info.status === "blocked") {
          const isClaude = Array.isArray(info.command) && info.command[0]?.toLowerCase().includes("claude");
          this.#feedback(isClaude
            ? "Claude Code paused for input (for a first-time folder trust prompt, press ↓ then Enter)."
            : "Agent paused for interactive input in the terminal below.");
        }
        if (info.live && !this.term) {
          if (!uncertain) this.#feedback("Waiting for terminal output…");
          const attaching = this.#start(room, botId, generation);
          this.attaching = attaching.catch(() => {
            if (generation === this.generation && !this.deliveryUncertain) this.#feedback("Could not connect to the terminal.");
          });
          await this.attaching;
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

  async #start(room, bot, generation) {
    await this.attaching;
    await new Promise((r) => requestAnimationFrame(r));
    if (generation !== this.generation || !this.open || !window.Terminal) return;
    const theme = window.matchMedia("(prefers-color-scheme: light)").matches ? LIGHT : DARK;
    this.term = new window.Terminal({ theme, fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12 });
    this.fit = new window.FitAddon.FitAddon();
    this.term.loadAddon(this.fit);
    this.term.open(this.els.term);
    try { this.fit.fit(); } catch {}
    const on = createChannel((msg) => {
      if (generation !== this.generation) return;
      if (msg.t === "data" && msg.d) {
        const raw = atob(msg.d);
        const bytes = new Uint8Array(raw.length);
        for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
        this.term?.write(bytes);
        this.#feedback("");
      } else if (msg.t === "close") {
        this.session = null;
        this.term?.dispose();
        this.term = null;
        this.els.term.replaceChildren();
        this.status(msg.reason ? `panel ended: ${msg.reason}` : "detached");
      }
    });
    const result = await transport.attachPanel({ room, bot, cols: this.term.cols, rows: this.term.rows, on });
    if (generation !== this.generation || !this.term) {
      await transport.detachPanel({ session: result.session }).catch(() => {});
      return;
    }
    this.session = result.session;
    this.term.onData((data) => {
      if (this.session != null) transport.terminalWrite({ session: this.session, data: toBase64(data) }).catch(() => {});
    });
    this.#syncSize();
  }

  #fit() {
    if (!this.open || !this.term || !this.fit) return;
    try { this.fit.fit(); this.#syncSize(); } catch {}
  }

  #refreshVisible() {
    if (!document.hidden && this.open && this.term) {
      this.#fit();
      this.term.refresh(0, this.term.rows - 1);
    }
  }

  #syncSize() {
    if (this.session != null && this.term) {
      transport.terminalResize({ session: this.session, cols: this.term.cols, rows: this.term.rows }).catch(() => {});
    }
  }

  #renderChrome(botId, bots) {
    const active = bots.find((b) => b.id === botId) || { id: botId, name: botId };
    avatarFill(this.els.avatar, active.name, true);
    this.els.title.textContent = active.name;
    this.els.bots.replaceChildren(...bots.map((b) => {
      const btn = element("button", "drawer-role", `@${b.name}`);
      btn.type = "button";
      btn.setAttribute("aria-pressed", String(b.id === botId));
      btn.addEventListener("click", () => this.context && this.show(this.context.room, b.id, this.bots));
      return btn;
    }));
    this.els.bots.hidden = !bots.length;
  }

  async #freshRestart() {
    if (!this.context) return;
    const { room, bot } = this.context;
    const btn = this.els.restart;
    if (btn) { btn.disabled = true; btn.textContent = "Restarting…"; }
    this.#feedback("Restarting Bot panel…");
    try {
      await transport.roomRestart({ room, bot, confirm: true });
      await this.show(room, bot, this.bots);
    } catch (err) {
      this.#feedback(String(err?.message || err));
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = "Fresh restart"; }
    }
  }

  close() {
    this.generation += 1;
    clearTimeout(this.timer);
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
    document.getElementById("app")?.classList.remove("drawer-open");
    if (this.full) this.setFullScreen(false);
    this.context = null;
    this.contextText = null;
    this.deliveryUncertain = false;
    if (restoreFocus && this.previousFocus?.isConnected) this.previousFocus.focus({ preventScroll: true });
    this.previousFocus = null;
  }
}

export function createTerminalDrawer() {
  return new TerminalDrawer({
    drawer: document.getElementById("drawer"),
    resize: document.getElementById("drawer-resize"),
    avatar: document.getElementById("drawer-avatar"),
    title: document.getElementById("drawer-title"),
    bots: document.getElementById("drawer-bots"),
    status: document.getElementById("drawer-status"),
    restart: document.getElementById("drawer-restart"),
    close: document.getElementById("drawer-close"),
    full: document.getElementById("drawer-fullscreen"),
    feedback: document.getElementById("drawer-feedback"),
    term: document.getElementById("drawer-term"),
    location: document.getElementById("drawer-location"),
  });
}
