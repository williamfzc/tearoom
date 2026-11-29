// The composer owns draft text and Room-role selection for desktop and LAN.
import { transport } from "./transport.js";
import { element } from "./ui.js";
export class Composer {
  constructor(els) {
    this.els = els;
    this.sending = false;
    this.roles = [];
    this.recipients = null;
    this.drafts = new Map();
    this.draftKey = null;
    this.mention = null;
    this.dismissed = null;
    this.active = 0;
    this.composing = false;
    this.options = [];
    this.setAuthor();
    this.#wire();
  }
  setAuthor(value) {
    if (transport.kind === "remote") {
      try {
        value = localStorage.getItem("tearoom.author");
      } catch {
        value = "";
      }
    }
    this.author = value?.trim() || "me";
  }
  error(text, warn = false) {
    const node = this.els.error;
    node.textContent = text || "";
    node.hidden = !text;
    node.classList.toggle("warn", warn);
  }
  setRoom(target, room, options = []) {
    const key = target ? JSON.stringify([target.root, target.id]) : null;
    const field = this.els.text;
    const priorRoster = key === this.draftKey ? this.roles : this.drafts.get(key)?.roster ?? [];
    const previous = this.#addressed();
    if (this.draftKey && key !== this.draftKey) this.drafts.set(this.draftKey, { text: field.value, to: this.recipients, roster: this.roles });
    this.roles = Array.isArray(room?.roles) ? room.roles : [];
    if (key !== this.draftKey) {
      this.draftKey = key;
      this.roleStates = null;
      const draft = this.drafts.get(key);
      field.value = draft?.text ?? "";
      this.recipients = draft?.to ?? null;
      this.dismissed = null;
      this.#closeSuggestions();
      this.error("");
    } else if (field.value && !this.recipients && previous[0] !== this.#addressed()[0]) {
      this.recipients = new Set(previous);
    }
    for (const role of this.recipients ?? []) {
      if (this.roles.includes(role) || (!priorRoster.includes(role) && options.some(({ name }) => name === role))) continue;
      this.recipients.delete(role);
      if (field.value) this.error("A recipient left. Review who should receive this draft.");
    }
    const { assign } = this.els;
    const purposes = new Map(options.map(({ name, description }) => [name, description]));
    const names = [...new Set([...this.roles, ...purposes.keys()])];
    assign.hidden = transport.kind !== "desktop" || !names.length;
    const choices = assign.querySelector(".overflow-items");
    const identity = JSON.stringify(names.map((name) => [name, this.roles.includes(name), purposes.get(name)]));
    if (choices.dataset.identity !== identity) {
      // Recipients split by membership so an assignment never reads like a
      // roster edit: saved roles outside the Room join it on send.
      const group = (heading, roleNames, caption) => {
        const section = element("div", "role-picker-group");
        section.append(element("p", "role-picker-heading", heading));
        if (caption) section.append(element("p", "role-picker-caption", caption));
        for (const name of roleNames) {
          const button = element("button", "", name);
          button.type = "button"; button.value = name;
          const purpose = purposes.get(name);
          if (purpose && purpose !== name) button.append(element("small", "role-picker-purpose", purpose));
          section.append(button);
        }
        return section;
      };
      const inRoom = names.filter((name) => this.roles.includes(name));
      const others = names.filter((name) => !this.roles.includes(name));
      choices.replaceChildren(...(inRoom.length ? [group("In this Room", inRoom)] : []),
        ...(others.length ? [group("Other roles", others, "Joins this Room when you send")] : []));
    }
    choices.dataset.identity = identity;
    this.#updateSuggestions();
    this.#renderRecipients();
    this.#resize();
    this.#updateSendState();
  }
  setRoleStates(states) { this.roleStates = states; this.#renderRecipients(); }
  clearDrafts() { this.setRoom(null); this.drafts = new Map(); }
  focus() { this.els.text.focus(); }
  restoreAssignment({ text, roles }) {
    this.els.text.value = text;
    this.recipients = new Set(roles);
    this.#renderRecipients();
    this.#resize();
    this.#updateSendState();
  }
  #addressed() {
    if (this.recipients) return [...this.recipients];
    return transport.kind === "desktop" && this.roles.length === 1 ? this.roles : [];
  }
  async send(target, loadHistory) {
    const text = this.els.text.value;
    if (!target || this.sending || !text.trim()) return;
    const to = this.#addressed();
    const chosen = this.recipients && [...this.recipients];
    const { draftKey, drafts } = this;
    const stillInRoom = () => this.drafts === drafts && this.draftKey === draftKey;
    this.sending = true;
    this.#updateSendState();
    this.#closeSuggestions();
    this.error("");
    try {
      const add = to.filter((role) => !this.roles.includes(role));
      if (add.length) await transport.updateRoomRoles({ root: target.root, room: target.id, add, remove: [] });
      const result = await transport.send({ root: target.root, room: target.id, text, to, author: this.author });
      const draft = stillInRoom()
        ? { text: this.els.text.value, to: this.recipients }
        : drafts.get(draftKey);
      if (draft?.text === text && (chosen === null ? draft.to === null
        : draft.to?.size === chosen.length && chosen.every((role) => draft.to.has(role)))) {
        drafts.delete(draftKey);
        if (stillInRoom()) {
          this.els.text.value = "";
          this.recipients = null;
        }
      }
      if (stillInRoom()) {
        this.#renderRecipients();
        this.#resize();
      }
      await loadHistory();
      if (result.warning && stillInRoom()) {
        this.error(`Message saved, but collaboration did not start: ${result.warning}`, true);
      }
      return result.warning ? "warning" : "sent";
    } catch (error) {
      if (stillInRoom()) this.error(String(error));
      return "failed";
    } finally {
      this.sending = false;
      this.#updateSendState();
    }
  }
  #renderRecipients() {
    const { selected } = this.els;
    const roles = this.#addressed();
    const queued = roles.length > 0 && roles.every((role) => this.roleStates?.get(role) === "working");
    this.els.bar.hidden = !roles.length && transport.kind !== "desktop";
    this.els.context.textContent = roles.length ? (queued ? "Queue for" : "To") : "Shared note";
    selected.replaceChildren(...roles.map((role) => {
      const chip = element("button", "address-chip"); chip.type = "button";
      chip.textContent = `@${role}${!queued && this.roleStates?.get(role) === "working" ? " · working" : ""} ×`;
      chip.setAttribute("aria-label", `Remove @${role}`);
      chip.addEventListener("click", () => {
        (this.recipients ??= new Set(roles)).delete(role);
        this.#renderRecipients(); this.focus(); this.#updateSuggestions();
      });
      return chip;
    }));
    this.els.text.placeholder = roles.length ? "Write to the selected roles…" : "Write a shared note…";
    if (transport.kind === "desktop") {
      const label = roles.length ? `${queued ? "Queue for" : "Send to"} ${roles.map((role) => `@${role}`).join(", ")}` : "Save shared note";
      this.els.send.setAttribute("aria-label", label); this.els.send.title = label;
    }
  }
  #closeSuggestions() {
    this.mention = null;
    this.options = [];
    const { suggestions, text } = this.els;
    suggestions.hidden = true; suggestions.replaceChildren();
    text.removeAttribute("aria-activedescendant");
  }
  #updateSuggestions() {
    const { text, suggestions } = this.els;
    const caret = text.selectionStart;
    const match = text.value.slice(0, caret).match(
      /(?:^|[\s\p{Script=Han}，。；：、！？])[@＠]([\p{L}\p{Nd}][\p{L}\p{Nd}_-]*|)$/u,
    );
    if (this.composing || document.activeElement !== text || caret !== text.selectionEnd || !match) {
      this.#closeSuggestions(); return;
    }
    const start = caret - match[1].length - 1;
    const key = `${start}:${match[1]}`;
    const prefix = match[1].toLowerCase();
    const options = this.roles.filter((role) =>
      !this.recipients?.has(role) && role.toLowerCase().startsWith(prefix),
    );
    if (key === this.dismissed || !options.length) {
      this.#closeSuggestions(); return;
    }
    if (key === this.mention?.key && options.length === this.options.length &&
        options.every((role, index) => role === this.options[index])) return;
    this.mention = { start, end: caret, key };
    this.options = options;
    this.active = 0;
    suggestions.replaceChildren(...options.map((role, index) => {
      const option = document.createElement("li"); option.id = `${suggestions.id}-${index}`;
      option.className = "mention-option"; option.setAttribute("role", "option");
      option.textContent = `@${role}`;
      option.addEventListener("pointerdown", (event) => event.preventDefault());
      option.addEventListener("click", () => this.#choose(role));
      return option;
    }));
    suggestions.hidden = false;
    this.#highlight();
  }
  #highlight() {
    const { suggestions, text } = this.els;
    for (const [index, option] of [...suggestions.children].entries()) {
      option.setAttribute("aria-selected", String(index === this.active));
    }
    const current = suggestions.children[this.active];
    text.setAttribute("aria-activedescendant", current.id);
    current.scrollIntoView({ block: "nearest" });
  }
  #choose(role) {
    const { text } = this.els;
    const { start, end } = this.mention;
    (this.recipients ??= new Set()).add(role);
    text.setRangeText("", start, end, "end");
    this.#closeSuggestions();
    this.#renderRecipients(); this.#resize(); this.#updateSendState();
    this.focus();
  }
  #updateSendState() { this.els.send.disabled = this.sending || !this.els.text.value.trim(); }
  #resize() {
    const { text } = this.els;
    text.style.height = "auto";
    text.style.height = `${Math.min(text.scrollHeight, 132)}px`;
  }
  #wire() {
    const { composer, text, assign } = this.els;
    assign.addEventListener("click", (event) => {
      const role = event.target.closest("button")?.value;
      if (!role) return;
      (this.recipients ??= new Set()).add(role);
      this.#renderRecipients(); this.focus();
    });
    composer.addEventListener("submit", (event) => {
      event.preventDefault();
      composer.dispatchEvent(new CustomEvent("tearoom:send", { bubbles: true }));
    });
    text.addEventListener("input", (event) => {
      this.dismissed = null;
      this.#resize(); this.#updateSendState();
      if (!event.isComposing) this.#updateSuggestions();
    });
    text.addEventListener("compositionstart", () => { this.composing = true; this.#closeSuggestions(); });
    text.addEventListener("compositionend", () => { this.composing = false; this.#updateSuggestions(); });
    text.addEventListener("blur", () => this.#closeSuggestions());
    text.addEventListener("click", () => this.#updateSuggestions());
    text.addEventListener("selectionchange", () => this.#updateSuggestions());
    text.addEventListener("keydown", (event) => {
      if (this.composing || event.isComposing || event.keyCode === 229) return;
      if (["ArrowUp", "ArrowDown", "Escape", "Enter", "Tab"].includes(event.key)) {
        this.#updateSuggestions();
      }
      if (this.mention) {
        switch (event.key) {
          case "ArrowUp":
          case "ArrowDown": {
            event.preventDefault();
            const step = event.key === "ArrowUp" ? -1 : 1;
            this.active = (this.active + step + this.options.length) % this.options.length;
            this.#highlight();
            return;
          }
          case "Escape":
            event.preventDefault();
            this.dismissed = this.mention.key;
            this.#closeSuggestions();
            return;
          case "Tab":
          case "Enter":
            if (event.shiftKey) break;
            event.preventDefault();
            this.#choose(this.options[this.active]);
            return;
        }
      }
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        if (!this.els.send.disabled) composer.requestSubmit();
      }
    });
    this.#updateSendState();
  }
}
