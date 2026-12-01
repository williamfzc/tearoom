// Room comment composer with @ Bot autocomplete (Room Bots + other saved Bots "Joins on send")
// and single idempotency-key reuse on retry.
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
  input.rows = 1;
  input.placeholder = "Write a comment, or type @ to wake a Bot…";
  draftWrap.append(input);

  const assignBtn = element("button", "send-assign", "@");
  assignBtn.type = "button";
  assignBtn.title = "Address a Bot";
  const sendBtn = element("button", "send", "Send");
  sendBtn.type = "submit";
  shell.append(draftWrap, assignBtn, sendBtn);

  const errEl = element("p", "error");
  errEl.hidden = true;
  inner.append(recipientsBar, mentionList, shell, errEl);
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

  const renderChips = () => {
    const botMap = new Map(allBots.map((b) => [b.id, b.name]));
    const rosterSet = new Set((detail?.roster || []).map((b) => b.id));
    recipientsBar.hidden = selectedIds.length === 0;
    recipientsBar.replaceChildren(
      ...selectedIds.map((id) => {
        const name = botMap.get(id) || id;
        const suffix = rosterSet.has(id) ? "" : " · Joins on send";
        const chip = element("button", "address-chip", `@${name}${suffix} ×`);
        chip.type = "button";
        chip.addEventListener("click", () => {
          selectedIds = selectedIds.filter((x) => x !== id);
          renderChips();
        });
        return chip;
      }),
    );
  };

  const mentions = initMentionInput({
    input,
    list: mentionList,
    candidates,
    onChoose: (name) => {
      const bot = allBots.find((b) => b.name === name);
      if (bot && !selectedIds.includes(bot.id)) {
        selectedIds.push(bot.id);
        renderChips();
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
      renderChips();
    } catch (err) {
      errEl.textContent = String(err?.message || err);
      errEl.hidden = false;
    } finally {
      sendBtn.disabled = false;
    }
  });

  return {
    el,
    setContext(nextDetail, bots) {
      detail = nextDetail;
      allBots = bots || [];
      renderChips();
    },
  };
}
