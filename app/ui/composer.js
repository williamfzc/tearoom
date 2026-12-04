// Self-explanatory Room composer: Orca-inspired default recipient auto-wake (no @ needed) with transparent override.
import { initMentionInput } from "./mention.js";
import { element } from "./ui.js";

function resolveDefaultRecipient(detail, records) {
  const roster = detail?.roster || [];
  if (!roster.length) return null;
  if (roster.length === 1) return roster[0].id;
  const rosterIds = new Set(roster.map((b) => b.id));
  // The latest ask still open is the one a plain reply most likely answers.
  const latestAsk = detail?.openAsks?.[detail.openAsks.length - 1]?.seq;
  if (latestAsk && Array.isArray(records)) {
    const ask = records.find((r) => r.seq === latestAsk);
    if (ask && rosterIds.has(ask.author)) return ask.author;
  }
  if (detail?.coordinator && rosterIds.has(detail.coordinator)) return detail.coordinator;
  if (Array.isArray(records)) {
    for (let i = records.length - 1; i >= 0; i -= 1) {
      if (rosterIds.has(records[i].author)) return records[i].author;
    }
  }
  return roster[0].id;
}

export function createComposer(host, { onSend, fixedRecipient = false }) {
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
  let roomRecords = [];
  let defaultId = null;
  let explicitIds = [];
  let mutedDefault = false;
  let pendingKey = null;
  let lastPayloadSig = "";

  const activeTargets = () => (explicitIds.length ? explicitIds : (!mutedDefault && defaultId ? [defaultId] : []));

  const candidates = () => {
    if (fixedRecipient) return [];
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
    const targets = activeTargets();
    const isDefault = explicitIds.length === 0 && targets.length === 1 && targets[0] === defaultId;
    recipientsBar.hidden = targets.length === 0;
    recipientsBar.replaceChildren(
      ...targets.map((id) => {
        const name = botMap.get(id) || id;
        const suffix = rosterSet.has(id) ? "" : " · joins Room";
        const chip = element("button", isDefault ? "address-chip default-chip" : "address-chip", `→ @${name}${suffix} ×`);
        chip.type = "button";
        if (fixedRecipient) return element("span", "address-chip", `→ @${name}`);
        chip.title = isDefault ? `Auto-wakes @${name} · click × for a quiet note` : `Remove @${name}`;
        chip.addEventListener("click", () => {
          if (isDefault) mutedDefault = true;
          else explicitIds = explicitIds.filter((x) => x !== id);
          syncModeUI();
        });
        return chip;
      }),
    );

    if (targets.length === 0) {
      input.placeholder = "Quiet note (wakes nobody) · type @ to wake a Bot…";
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", "Send");
      sendBtn.title = "Send quiet note (wakes nobody)";
      sendBtn.classList.remove("addressed");
    } else if (targets.length === 1) {
      const name = botMap.get(targets[0]) || targets[0];
      input.placeholder = `Message @${name}…`;
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", `Send to @${name}`);
      sendBtn.title = `Send and wake @${name}`;
      sendBtn.classList.add("addressed");
    } else {
      input.placeholder = `Message ${targets.length} Bots…`;
      sendBtn.textContent = "Send";
      sendBtn.setAttribute("aria-label", `Send to ${targets.length} Bots`);
      sendBtn.title = `Send and wake ${targets.length} Bots`;
      sendBtn.classList.add("addressed");
    }
  };

  const mentions = initMentionInput({
    input,
    list: mentionList,
    candidates,
    onChoose: (name) => {
      const bot = allBots.find((b) => b.name === name);
      if (bot && !explicitIds.includes(bot.id)) {
        mutedDefault = false;
        explicitIds.push(bot.id);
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
    if (sendBtn.disabled) return;
    const text = input.value.trim();
    if (!text) return;
    errEl.hidden = true;
    const targets = activeTargets();
    const sig = JSON.stringify([fixedRecipient ? null : detail?.id, text, targets]);
    if (sig !== lastPayloadSig || !pendingKey) {
      pendingKey = `ui-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
      lastPayloadSig = sig;
    }
    const rosterSet = new Set((detail?.roster || []).map((b) => b.id));
    const joinIds = targets.filter((id) => !rosterSet.has(id));
    sendBtn.disabled = true;
    try {
      await onSend({ text, to: [...targets], joinIds, idempotencyKey: pendingKey });
      input.value = "";
      explicitIds = [];
      mutedDefault = false;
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
      if (botId && botId !== "owner" && botId !== "tearoom") {
        mutedDefault = false;
        if (!explicitIds.includes(botId)) explicitIds = [botId];
        syncModeUI();
      }
      input.focus();
    },
    setContext(nextDetail, bots, records = null) {
      const changedRoom = detail?.id !== nextDetail?.id;
      detail = nextDetail;
      allBots = bots || [];
      if (Array.isArray(records)) roomRecords = records;
      defaultId = resolveDefaultRecipient(detail, roomRecords);
      if (changedRoom) {
        explicitIds = [];
        mutedDefault = false;
      }
      syncModeUI();
    },
  };
}
