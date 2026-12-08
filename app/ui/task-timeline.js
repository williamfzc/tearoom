// Task Side Peek interactive stream: Decision cards, unified Timeline, and Comment composer.
import { initMentionInput, mentionedNames } from "./mention.js";
import { dayKey, renderLiveWorkersStrip, renderRecordNode } from "./task-timeline-events.js";
import { idempotency, transport } from "./transport.js";
import { element, formatRelativeTime, renderRichText } from "./ui.js";

const drafts = new Map();

function botName(bots, id) {
  if (id === "owner") return "You";
  return bots.find((b) => b.id === id)?.name || id;
}

function actorLabel(bots, author) {
  if (!author || author === "owner") return "You";
  if (author === "tearoom") return "System";
  if (author.startsWith("w-")) return author;
  return `@${botName(bots, author)}`;
}

function renderTaskDecisions(task, bots, mutate) {
  const wrap = element("div", "task-decisions");
  const asks = task.openAsks || [];
  if (!asks.length) return null;

  for (const ask of asks) {
    const card = element("section", "decision-card");
    card.dataset.askSeq = String(ask.seq);
    const head = element("div", "decision-head");
    head.append(
      element("span", "status-dot needs-you"),
      element("span", "decision-author", actorLabel(bots, ask.author)),
      element("span", "decision-tag", "Needs you"),
    );
    card.append(head);

    if (ask.text) {
      const q = element("div", "decision-question");
      renderRichText(q, ask.text);
      card.append(q);
    }

    const opts = (Array.isArray(ask.options) ? ask.options : [])
      .map((opt) => typeof opt === "string" ? opt : (opt?.label || opt?.text || ""))
      .filter(Boolean);
    let selected = "";
    const form = element("form", "decision-form");
    const list = element("div", "decision-options");
    const custom = element("input", "text-input decision-other");
    custom.placeholder = "Other reply…";
    custom.setAttribute("aria-label", "Custom decision reply");
    custom.hidden = opts.length > 0;

    for (const labelText of opts) {
      const row = element("label", "decision-option");
      const radio = Object.assign(document.createElement("input"), {
        type: "radio", name: `ask-${ask.seq}`, value: labelText,
      });
      radio.addEventListener("change", () => { selected = labelText; custom.hidden = true; updateSendState(); });
      row.append(radio, element("span", "", labelText));
      list.append(row);
    }
    if (opts.length) {
      const row = element("label", "decision-option");
      const radio = Object.assign(document.createElement("input"), {
        type: "radio", name: `ask-${ask.seq}`, value: "__other__",
      });
      radio.addEventListener("change", () => { selected = "__other__"; custom.hidden = false; custom.focus(); updateSendState(); });
      row.append(radio, element("span", "", "Other…"));
      list.append(row);
    }

    const actions = element("div", "decision-actions");
    const send = Object.assign(element("button", "primary", "Send reply"), { type: "submit", disabled: true });
    const replyKey = idempotency(`ask-${ask.seq}`);
    const updateSendState = () => {
      const text = selected === "__other__" || !opts.length ? custom.value.trim() : selected;
      send.disabled = !text;
    };
    custom.addEventListener("input", updateSendState);
    actions.append(send);
    form.append(list, custom, actions);
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const text = selected === "__other__" || !opts.length ? custom.value.trim() : selected;
      if (!text) return;
      send.disabled = true;
      const asker = bots.find((bot) => bot.id === ask.author || bot.name === ask.author);
      const ok = await mutate(() => transport.taskNote({
        task: task.id, text, to: asker ? [asker.id] : undefined,
        replyTo: ask.seq, idempotencyKey: replyKey,
      }));
      if (!ok) updateSendState();
    });
    card.append(form);
    wrap.append(card);
  }
  return wrap;
}

export function renderTaskTimeline(task, records = [], workers = [], bots = [], onTerminal = null, mutate = null) {
  const section = element("section", "timeline-section");
  const liveStrip = renderLiveWorkersStrip(workers, onTerminal, mutate);
  if (!records.length && !liveStrip && !task.openAsks?.length) {
    section.append(element("p", "muted timeline-empty", "No activity yet."));
    return section;
  }

  const workerById = new Map(workers.map((w) => [w.id, w]));
  const list = element("div", "timeline-list");
  const decisionCards = new Map(Array.from(renderTaskDecisions(task, bots, mutate)?.children || [])
    .map((card) => [Number(card.dataset.askSeq), card]));
  const shownResults = new Map(records
    .filter(({ content }) => content?.type === "worker_done" && content.result_seq && content.text)
    .map(({ content }) => [content.result_seq, content.text]));
  let currentDay = "";
  for (const rec of records) {
    if (rec.content?.type === "worker_report" && shownResults.get(rec.seq) === rec.content.text) continue;
    const day = dayKey(rec.at);
    if (day && day !== currentDay) {
      currentDay = day;
      list.append(element("div", "timeline-day", day));
    }
    const decision = decisionCards.get(rec.seq);
    list.append(decision || renderRecordNode(rec, bots, workerById));
    decisionCards.delete(rec.seq);
  }
  list.append(...decisionCards.values());
  if (liveStrip) list.append(liveStrip);
  section.append(list);
  return section;
}

export function renderTaskComposerBar(task, bots, mutate) {
  if (!drafts.has(task.id)) drafts.set(task.id, { text: "", key: null });
  const draft = drafts.get(task.id);

  const dock = element("div", "task-composer-dock");
  const form = element("form", "task-comment-form");
  const entry = element("div", "composer-entry");
  const input = element("textarea", "task-comment-input");
  input.name = "task_comment";
  input.rows = 1;
  input.value = draft.text;
  input.setAttribute("aria-label", "Task comment");
  input.placeholder = "Write a comment…";

  const list = element("ul", "mention-list");
  list.id = `task-mentions-${task.id}`;
  list.setAttribute("role", "listbox");
  list.hidden = true;
  input.setAttribute("aria-controls", list.id);
  const resize = () => { input.style.height = "auto"; input.style.height = `${Math.min(input.scrollHeight, 120)}px`; };
  const explicitRecipients = () => {
    const names = mentionedNames(input.value);
    return bots.filter((bot) => names.has(bot.name)).map((bot) => bot.id);
  };
  const hint = element("span", "task-comment-hint");
  hint.id = `task-comment-hint-${task.id}`;
  input.setAttribute("aria-describedby", hint.id);
  const updateHint = () => {
    const ids = [...(task.assignees || [])];
    for (const id of explicitRecipients()) if (!ids.includes(id)) ids.push(id);
    const names = ids.map((id) => `@${botName(bots, id)}`);
    const text = names.length ? `Wakes ${names.join(", ")}` : (bots.length ? "Type @ to wake a Bot" : "");
    if (hint.textContent !== text) hint.textContent = text;
  };
  updateHint();

  const send = Object.assign(element("button", "primary", "Send comment"), { type: "submit", disabled: !input.value.trim() });
  const suggestions = initMentionInput({
    input, list,
    candidates: () => bots.map((b) => ({ name: b.name, purpose: b.purpose || "" })),
    onChoose(name) {
      input.setRangeText(`@${name} `, input.selectionStart, input.selectionEnd, "end");
      draft.text = input.value;
      send.disabled = !draft.text.trim();
      updateHint();
      resize();
    },
  });
  input.addEventListener("input", () => {
    draft.text = input.value;
    send.disabled = !draft.text.trim();
    updateHint();
    resize();
  });
  input.addEventListener("keydown", (event) => {
    if (suggestions.keydown(event)) { event.stopPropagation(); return; }
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); form.requestSubmit(); }
  });

  entry.append(input, list);
  const row = element("div", "task-comment-row");
  row.append(hint, send);
  form.append(entry, row);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (!text || send.disabled) return;
    const targets = explicitRecipients();
    const signature = JSON.stringify([text, targets]);
    if (!draft.key || draft.sig !== signature) { draft.sig = signature; draft.key = idempotency("task-note"); }
    const key = draft.key;
    send.disabled = true;
    input.readOnly = true;
    input.focus({ preventScroll: true });
    await mutate(async () => {
      await transport.taskNote({ task: task.id, text, to: targets.length ? targets : undefined, idempotencyKey: key });
      if (draft.key === key && draft.text.trim() === text) Object.assign(draft, { text: "", key: null, sig: "" });
    });
    input.readOnly = false;
    input.value = draft.text;
    send.disabled = !input.value.trim();
    updateHint();
    resize();
  });
  queueMicrotask(resize);
  dock.append(form);
  return dock;
}
