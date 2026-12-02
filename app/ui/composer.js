// Self-explanatory Room composer: distinguishes "Save note" (quiet) from "Send to @Bot" (wakes).
import { initMentionInput } from "./mention.js";
import { element } from "./ui.js";

export function createComposer(host, { onSend }) {
  const el = element("form", "composer");
  el.autocomplete = "off";
  const inner = element("div", "composer-inner");
  const recipientsBar = element("div", "selected-recipients");
  recipientsBar.hidden = true;
  const mentionList = element("ul", "mention-options");
  mentionList.id = `composer-mentions-${Math.random().toString(36).slice(2, 7)}`;
  mentionList.setAttribute("role", "listbox");
  mentionList.hidden = true;

  const shell = element("div", "input-shell");
  const draftWrap = element("div", "draft");
  const input = document.createElement("textarea");
  input.id = "text";
  input.name = "comment";
  input.rows = 1;
  input.setAttribute("aria-label", "Write a comment");
  input.placeholder = "Write a note or @Bot instruction…";
  draftWrap.append(input);

  const assignBtn = element("button", "send-assign", "@");
  assignBtn.type = "button";
  assignBtn.setAttribute("aria-label", "Mention a Bot");
  assignBtn.title = "Wake a Bot with @";
  const sendBtn = element("button", "send", "Save note");
  sendBtn.type = "submit";
  shell.append(draftWrap, assignBtn, sendBtn);

  const hintEl = element("p", "composer-hint", "Shared note · wakes nobody. Type @ to wake a Bot.");
  const errEl = element("p", "error");
  errEl.setAttribute("role", "alert");
  errEl.hidden = true;
  inner.append(recipientsBar, mentionList, shell, hintEl, errEl);
  el.append(inner);
  host.replaceChildren(el);

  let detail = null;
  let allBots = [];
  let selectedIds = [];
  let pendingKey = null;
  let lastPayloadSig = "";

  const candidates = () => {
    const rosterSet = new Set((detail?.roster || []).map((b) => b.id));
    return allBots.map((b) => ({
      id: b.id,
      name: b.name,
      note: rosterSet.has(b.id) ? (b.purpose || "In this Room") : "Joins on send",
    }));
  };

  const syncModeUI = () => {
    const botMap = new Map(allBots.map((b) => [b.id, b.name]));
    const rosterSet = new Set((detail?.roster || []).map((b) => b.id));
    recipientsBar.hidden = selectedIds.length === 0;
    recipientsBar.replaceChildren(
      ...selectedIds.map((id) => {
        const name = botMap.get(id) || id;
        const suffix = rosterSet.has(id) ? "" : " · joins Room";
        const chip = element("button", "address-chip", `@${name}${suffix} ×`);
        chip.type = "button";
        chip.addEventListener("click", () => {
          selectedIds = selectedIds.filter((x) => x !== id);
          syncModeUI();
        });
        return chip;
      }),
    );

    if (selectedIds.length === 0) {
      sendBtn.textContent = "Save note";
      sendBtn.classList.remove("addressed");
      hintEl.textContent = "Shared note · wakes nobody. Type @ to wake a Bot.";
    } else if (selectedIds.length === 1) {
      const name = botMap.get(selectedIds[0]) || selectedIds[0];
      sendBtn.textContent = `Send to @${name}`;
      sendBtn.classList.add("addressed");
      hintEl.textContent = `Wakes @${name} in this Room · Enter to send, Shift+Enter for new line.`;
    } else {
      sendBtn.textContent = `Send to ${selectedIds.length} Bots`;
      sendBtn.classList.add("addressed");
      hintEl.textContent = `Wakes ${selectedIds.length} Bots in this Room · Enter to send, Shift+Enter for new line.`;
    }
  };

  const mentions = initMentionInput({
    input,
    list: mentionList,
    candidates,
    onChoose: (name) => {
      const bot = allBots.find((b) => b.name === name);
      if (bot && !selectedIds.includes(bot.id)) {
        selectedIds.push(bot.id);
        syncModeUI();
      }
    },
  });

  assignBtn.addEventListener("click", () => mentions.open());
  input.addEventListener("keydown", (e) => {
    if (mentions.keydown(e)) return;
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      el.requestSubmit();
    }
  });

  el.addEventListener("submit", async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    errEl.hidden = true;
    const sig = JSON.stringify([detail?.id, text, selectedIds]);
    if (sig !== lastPayloadSig || !pendingKey) {
      pendingKey = `ui-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
      lastPayloadSig = sig;
    }
    const rosterSet = new Set((detail?.roster || []).map((b) => b.id));
    const joinIds = selectedIds.filter((id) => !rosterSet.has(id));
    sendBtn.disabled = true;
    try {
      await onSend({ text, to: [...selectedIds], joinIds, idempotencyKey: pendingKey });
      input.value = "";
      selectedIds = [];
      pendingKey = null;
      lastPayloadSig = "";
      syncModeUI();
    } catch (err) {
      errEl.textContent = String(err?.message || err);
      errEl.hidden = false;
    } finally {
      sendBtn.disabled = false;
    }
  });

  syncModeUI();
  return {
    el,
    setContext(nextDetail, bots) {
      detail = nextDetail;
      allBots = bots || [];
      syncModeUI();
    },
  };
}
