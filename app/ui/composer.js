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
  input.placeholder = "Reply or @mention…";
  draftWrap.append(input);

  const sendBtn = element("button", "send", "Send");
  sendBtn.type = "submit";
  sendBtn.setAttribute("aria-label", "Send");
  shell.append(draftWrap, sendBtn);

  const errEl = element("p", "error");
  errEl.setAttribute("role", "alert");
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
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", "Send");
      sendBtn.title = "Send comment";
      sendBtn.classList.remove("addressed");
    } else if (selectedIds.length === 1) {
      const name = botMap.get(selectedIds[0]) || selectedIds[0];
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", `Send to @${name}`);
      sendBtn.title = `Send and wake @${name}`;
      sendBtn.classList.add("addressed");
    } else {
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", `Send to ${selectedIds.length} Bots`);
      sendBtn.title = `Send and wake ${selectedIds.length} Bots`;
      sendBtn.classList.add("addressed");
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
    replyTo(botId) {
      if (botId && botId !== "owner" && botId !== "tearoom" && !selectedIds.includes(botId)) {
        selectedIds.push(botId);
        syncModeUI();
      }
      input.focus();
    },
    setContext(nextDetail, bots) {
      detail = nextDetail;
      allBots = bots || [];
      syncModeUI();
    },
  };
}
