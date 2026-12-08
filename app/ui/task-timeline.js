// Task Side Peek interactive stream: Decision cards, unified Timeline, and Comment composer.
import { createComposer } from "./composer.js";
import { jumpToRecord } from "./reply.js";
import { dayKey, renderRecordNode } from "./task-timeline-events.js";
import { idempotency, transport } from "./src/ipc/transport.ts";
import { element, renderRichText } from "./ui.js";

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
    card.dataset.seq = String(ask.seq);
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

export function renderTaskTimeline(task, records = [], workers = [], bots = [], onReply = null) {
  const section = element("section", "timeline-section");
  const openAsks = new Set((task.openAsks || []).map((ask) => ask.seq));
  const activity = records.filter((record) => !openAsks.has(record.seq));
  if (!activity.length) {
    section.append(element("p", "muted timeline-empty", "No activity yet."));
    return section;
  }

  const workerById = new Map(workers.map((w) => [w.id, w]));
  const recordsById = new Map(records.map((record) => [record.seq, record]));
  const replyContext = { recordsById, onReply, onJump: (seq) => jumpToRecord(section.closest(".peek-scroll"), seq) };
  const list = element("div", "timeline-list");
  const shownResults = new Map(records
    .filter(({ content }) => content?.type === "worker_done" && content.result_seq && content.text)
    .map(({ content }) => [content.result_seq, content.text]));
  let currentDay = "";
  for (const rec of activity) {
    if (rec.content?.type === "worker_report" && shownResults.get(rec.seq) === rec.content.text) continue;
    const day = dayKey(rec.at);
    if (day && day !== currentDay) {
      currentDay = day;
      list.append(element("div", "timeline-day", day));
    }
    list.append(renderRecordNode(rec, bots, workerById, replyContext, task.id));
  }
  section.append(list);
  return section;
}

export function renderTaskComposerBar(task, bots, mutate) {
  const hint = element("span", "task-comment-hint");
  hint.id = `task-comment-hint-${task.id}`;
  const dock = element("div", "task-composer-dock");
  const recipients = (names, reply) => {
    const ids = [...(task.assignees || [])];
    for (const bot of bots) {
      if ((names.has(bot.name) || bot.id === reply?.author) && !ids.includes(bot.id)) ids.push(bot.id);
    }
    return ids;
  };
  const composer = createComposer({
    storageKey: `task:${task.id}`,
    scope: "task", id: task.id, name: "task_comment",
    formClass: "task-comment-form", rowClass: "task-comment-row",
    ariaLabel: "Task comment", submitLabel: "Send comment",
    placeholder: "Write a comment…", description: hint,
    idempotencyScope: "task-note",
    candidates: () => bots,
    recipients,
    onChange({ names, reply }) {
      const routed = recipients(names, reply);
      const namesText = routed.map((id) => `@${botName(bots, id)}`);
      hint.textContent = namesText.length
        ? `Wakes ${namesText.join(", ")}`
        : (bots.length ? "Type @ to wake a Bot" : "");
    },
    async send({ text, to, replyTo, attachments, key }, clear) {
      await mutate(async () => {
        await transport.taskNote({
          task: task.id, text, to: to.length ? to : undefined,
          replyTo, attachments, idempotencyKey: key,
        });
        clear();
      });
    },
  });
  dock.append(composer.form);
  return { dock, replyTo: composer.replyTo };
}
