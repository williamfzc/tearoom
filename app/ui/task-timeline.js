// Task Side Peek interactive stream: Decision cards, unified Timeline, and Comment composer.
import { initMentionInput, mentionedNames } from "./mention.js";
import { idempotency, transport } from "./transport.js";
import { element, formatRelativeTime, renderRichText, taskStatusLabels } from "./ui.js";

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

export function renderTaskDecisions(task, bots, mutate) {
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
      element("span", "decision-tag", "Decision"),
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

export function renderTaskTimeline(_task, records = [], workers = [], bots = []) {
  const section = element("section", "timeline-section");
  section.append(element("h2", "section-title", "Timeline"));
  if (!records.length) {
    section.append(element("p", "muted timeline-empty", "No activity yet."));
    return section;
  }

  const workerById = new Map(workers.map((w) => [w.id, w]));
  const list = element("div", "timeline-list");
  for (const rec of records) {
    const c = rec.content || {};
    const kind = c?.type;
    if (kind === "task_status") {
      const row = element("div", "timeline-event");
      const label = taskStatusLabels[c.to] || c.to || "updated";
      const reason = c.text ? ` · ${c.text}` : "";
      row.append(
        element("span", "timeline-dot"),
        element("span", "timeline-event-text", `${actorLabel(bots, rec.author)} moved to ${label}${reason}`),
        element("span", "timeline-time", formatRelativeTime(rec.at)),
      );
      list.append(row);
      continue;
    }

    const item = element("article", `timeline-item${kind?.startsWith("worker_") ? " is-worker" : ""}`);
    item.dataset.seq = String(rec.seq);
    const head = element("div", "timeline-head");
    const who = kind === "worker_spawn"
      ? `Spawned ${c.worker_id || "worker"}`
      : kind === "worker_done"
        ? `Worker ${c.worker_id || ""} ${c.state || "settled"}`
        : kind === "worker_report"
          ? `Report · ${c.worker_id || rec.author}`
          : actorLabel(bots, rec.author);
    head.append(element("span", `timeline-author${rec.author === "owner" ? " is-owner" : ""}`, who));

    if (Array.isArray(c.mentions) && c.mentions.length) {
      const targets = c.mentions.map((id) => `@${botName(bots, id)}`).join(" ");
      head.append(element("span", "timeline-route", targets));
    }
    if (c.reply_to) head.append(element("span", "timeline-reply", `Reply e${c.reply_to}`));
    head.append(element("span", "timeline-time", formatRelativeTime(rec.at)));
    item.append(head);

    const text = kind === "worker_spawn"
      ? c.prompt
      : typeof c === "string"
        ? c
        : (c.text || c.note || c.diagnostic_tail || "");
    if (text) {
      const body = element("div", "timeline-body");
      renderRichText(body, text);
      item.append(body);
    } else if (kind === "worker_done" && workerById.get(c.worker_id)?.error) {
      item.append(element("p", "error", workerById.get(c.worker_id).error));
    }
    list.append(item);
  }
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
