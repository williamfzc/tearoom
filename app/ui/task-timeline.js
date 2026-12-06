// Task Side Peek interactive stream: Decision cards, unified Timeline, and Comment composer.
import { initMentionInput } from "./mention.js";
import { idempotency, transport } from "./transport.js";
import { element, formatRelativeTime, renderRichText, taskStatusLabels } from "./ui.js";

const drafts = new Map();
const skippedAsks = new Set();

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
  const asks = (task.openAsks || []).filter((a) => !skippedAsks.has(`${task.id}:${a.seq}`));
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

    const opts = Array.isArray(ask.options) ? ask.options : [];
    let selected = typeof opts[0] === "string" ? opts[0] : (opts[0]?.label || opts[0]?.text || "");
    const form = element("form", "decision-form");
    const list = element("div", "decision-options");
    const custom = element("input", "text-input decision-other");
    custom.placeholder = "Other reply…";
    custom.setAttribute("aria-label", "Custom decision reply");
    custom.hidden = opts.length > 0;

    for (const [idx, opt] of opts.entries()) {
      const labelText = typeof opt === "string" ? opt : (opt?.label || opt?.text || "");
      if (!labelText) continue;
      const row = element("label", "decision-option");
      const radio = Object.assign(document.createElement("input"), {
        type: "radio", name: `ask-${ask.seq}`, value: labelText, checked: idx === 0,
      });
      radio.addEventListener("change", () => { selected = labelText; custom.hidden = true; });
      row.append(radio, element("span", "", labelText));
      list.append(row);
    }
    if (opts.length) {
      const row = element("label", "decision-option");
      const radio = Object.assign(document.createElement("input"), {
        type: "radio", name: `ask-${ask.seq}`, value: "__other__",
      });
      radio.addEventListener("change", () => { selected = "__other__"; custom.hidden = false; custom.focus(); });
      row.append(radio, element("span", "", "Other…"));
      list.append(row);
    }

    const actions = element("div", "decision-actions");
    const skip = Object.assign(element("button", "secondary", "Skip"), { type: "button" });
    skip.addEventListener("click", () => { skippedAsks.add(`${task.id}:${ask.seq}`); card.remove(); });
    const send = Object.assign(element("button", "primary", "Send"), { type: "submit" });
    actions.append(skip, send);
    form.append(list, custom, actions);
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const text = selected === "__other__" || !opts.length ? custom.value.trim() : selected;
      if (!text) return;
      send.disabled = true;
      await mutate(() => transport.taskNote({
        task: task.id, text, replyTo: ask.seq, idempotencyKey: idempotency(`ask-${ask.seq}`),
      }));
      send.disabled = false;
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
    section.append(element("p", "muted timeline-empty", "No activity yet. Add a comment below to wake assignees."));
    return section;
  }

  const workerById = new Map(workers.map((w) => [w.id, w]));
  const list = element("div", "timeline-list");
  for (const rec of records) {
    const c = rec.content || {};
    const kind = c?.type;
    if (kind === "task_status") {
      const row = element("div", "timeline-event");
      const label = taskStatusLabels[c.status] || c.status || "updated";
      const reason = c.note ? ` · ${c.note}` : "";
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
  if (!drafts.has(task.id)) drafts.set(task.id, { text: "", extraTo: new Set(), key: null });
  const draft = drafts.get(task.id);
  const assignees = (task.assignees || []).map((id) => `@${botName(bots, id)}`);

  const dock = element("div", "task-composer-dock");
  const form = element("form", "task-comment-form");
  const entry = element("div", "composer-entry");
  const input = element("textarea", "task-comment-input");
  input.name = "task_comment";
  input.rows = 1;
  input.value = draft.text;
  input.setAttribute("aria-label", "Task comment");
  input.placeholder = assignees.length
    ? `Comment · wakes ${assignees.join(", ")}…`
    : "Comment · @mention a Bot to wake…";

  const list = element("ul", "mention-list");
  list.setAttribute("role", "listbox");
  list.hidden = true;
  const resize = () => { input.style.height = "auto"; input.style.height = `${Math.min(input.scrollHeight, 120)}px`; };

  const send = Object.assign(element("button", "primary", "Send"), { type: "submit", disabled: !input.value.trim() });
  const suggestions = initMentionInput({
    input, list,
    candidates: () => bots.map((b) => ({ name: b.name, purpose: b.purpose || "" })),
    onChoose(name) {
      const target = bots.find((b) => b.name === name);
      if (target) draft.extraTo.add(target.id);
      input.setRangeText(`@${name} `, input.selectionStart, input.selectionEnd, "end");
      draft.text = input.value;
      send.disabled = !draft.text.trim();
      resize();
    },
  });
  input.addEventListener("input", () => { draft.text = input.value; send.disabled = !draft.text.trim(); resize(); });
  input.addEventListener("keydown", (event) => {
    if (suggestions.keydown(event)) { event.stopPropagation(); return; }
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); form.requestSubmit(); }
  });

  entry.append(input, list);
  const row = element("div", "task-comment-row");
  row.append(
    element("span", "task-comment-hint", assignees.length ? `Wakes ${assignees.join(", ")}` : "Type @ to wake a Bot"),
    send,
  );
  form.append(entry, row);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (!text || send.disabled) return;
    const mentionedIds = [...draft.extraTo];
    for (const b of bots) {
      if (new RegExp(`(?:^|\\s)@${b.name.replace(/[.*+?^${}()|[\\]\\\\]/g, "\\$&")}(?=\\b|\\s|$)`).test(text)
        && !mentionedIds.includes(b.id)) mentionedIds.push(b.id);
    }
    if (!draft.key || draft.sig !== text) { draft.sig = text; draft.key = idempotency("task-note"); }
    const key = draft.key;
    send.disabled = true;
    const ok = await mutate(() => transport.taskNote({
      task: task.id, text, to: mentionedIds.length ? mentionedIds : undefined, idempotencyKey: key,
    }));
    if (ok) {
      Object.assign(draft, { text: "", extraTo: new Set(), key: null, sig: "" });
      input.value = "";
      resize();
    } else {
      send.disabled = false;
    }
  });
  queueMicrotask(resize);
  dock.append(form);
  return dock;
}
