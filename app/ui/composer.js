// The composer owns draft text and Room-role selection for desktop and LAN.
import { transport } from "./transport.js";
import { element } from "./ui.js";
import { initMentionInput } from "./mention.js";
export class Composer {
  constructor(els) {
    this.els = els;
    this.sending = false;
    this.roles = [];
    this.recipients = null;
    this.drafts = new Map();
    this.draftKey = null;
    this.roleOptions = [];
    this.mentions = initMentionInput({
      input: els.text,
      list: els.suggestions,
      // Room members first, then saved Roles from the library — choosing one
      // that is not in the Room yet joins it on send.
      candidates: () => {
        const purposeOf = new Map(this.roleOptions.map(({ name, description }) => [name, description]));
        return [...new Set([...this.roles, ...purposeOf.keys()])]
          .filter((name) => !this.recipients?.has(name))
          .map((name) => ({
            name,
            note: [purposeOf.get(name),
              this.roles.includes(name) ? "" : "Joins on send"].filter(Boolean).join(" · "),
          }));
      },
      onChoose: (name) => {
        (this.recipients ??= new Set()).add(name);
        this.#renderRecipients(); this.#resize(); this.#updateSendState();
      },
    });
    this.setAuthor();
    els.assign.addEventListener("pointerdown", (event) => event.preventDefault());
    els.assign.addEventListener("click", () => this.mentions.open());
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
      this.mentions.close();
      this.error("");
    } else if (field.value && !this.recipients && previous[0] !== this.#addressed()[0]) {
      this.recipients = new Set(previous);
    }
    for (const role of this.recipients ?? []) {
      if (this.roles.includes(role) || (!priorRoster.includes(role) && options.some(({ name }) => name === role))) continue;
      this.recipients.delete(role);
      if (field.value) this.error("A recipient left. Review who should receive this draft.");
    }
    // Saved Roles outside the Room stay addressable: an @ mention adds them
    // to the draft and the send invites them, so assignment never needs a
    // separate roster step.
    this.roleOptions = options;
    this.mentions.update();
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
    let invited = false;
    this.#updateSendState();
    this.mentions.close();
    this.error("");
    try {
      const add = to.filter((role) => !this.roles.includes(role));
      if (add.length) await transport.updateRoomRoles({ root: target.root, room: target.id, add, remove: [] });
      invited = add.length > 0;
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
      if (stillInRoom()) {
        this.error(invited ? `The Role joined this Room, but the message could not be sent. ${error}` : String(error));
      }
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
    if (roles.length !== selected.children.length || roles.some((role, index) => role !== selected.children[index].dataset.role)) {
      selected.replaceChildren(...roles.map((role) => {
        const chip = element("button", "address-chip"); chip.type = "button";
        chip.dataset.role = role;
        chip.setAttribute("aria-label", `Remove @${role}`);
        chip.addEventListener("click", () => {
          (this.recipients ??= new Set(this.#addressed())).delete(role);
          this.#renderRecipients(); this.focus(); this.mentions.update();
        });
        return chip;
      }));
    }
    roles.forEach((role, index) => {
      const chip = selected.children[index];
      const activity = !queued && this.roleStates?.get(role) === "working" ? " · working" : "";
      const join = this.roles.includes(role) ? "" : " · joins on send";
      const label = `@${role}${activity}${join} ×`;
      if (chip.textContent !== label) chip.textContent = label;
    });
    const hasAssignable = [...this.roles, ...this.roleOptions.map(({ name }) => name)]
      .some((name) => !roles.includes(name));
    this.els.assign.hidden = !hasAssignable;
    this.els.text.placeholder = roles.length ? "Write to the selected roles…"
      : hasAssignable ? "Write a shared note, or @ a Role to assign…" : "Write a shared note…";
    if (transport.kind === "desktop") {
      const label = roles.length ? `${queued ? "Queue for" : "Send to"} ${roles.map((role) => `@${role}`).join(", ")}` : "Save shared note";
      this.els.send.setAttribute("aria-label", label); this.els.send.title = label;
    }
  }
  #updateSendState() { this.els.send.disabled = this.sending || !this.els.text.value.trim(); }
  #resize() {
    const { text } = this.els;
    text.style.height = "auto";
    text.style.height = `${Math.min(text.scrollHeight, 132)}px`;
  }
  #wire() {
    const { composer, text } = this.els;
    composer.addEventListener("submit", (event) => {
      event.preventDefault();
      composer.dispatchEvent(new CustomEvent("tearoom:send", { bubbles: true }));
    });
    text.addEventListener("input", () => { this.#resize(); this.#updateSendState(); });
    text.addEventListener("keydown", (event) => {
      if (this.mentions.keydown(event)) return;
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        if (!this.els.send.disabled) composer.requestSubmit();
      }
    });
    this.#updateSendState();
  }
}
