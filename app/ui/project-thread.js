// Project Thread: clean conversation stream, live Bot working status, Asks, Wakes, and docked composer.
import { initMentionInput } from "./mention.js";
import { idempotency, transport } from "./transport.js";
import { element, icon, initials, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";

const drafts = new Map();
const reasonOf = (item) => (typeof item === "string" ? item : item?.reason);

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
}

function setDisabled(target, disabled) {
  if (!target) return;
  if (target.tagName === "BUTTON") target.disabled = disabled;
  else for (const btn of target.querySelectorAll?.("button") || []) btn.disabled = disabled;
}

export function renderProjectThread(project, records, { bots, tasks = [], onTask, onTerminal, onWakeTerminal, onRefresh, onError }) {
  const host = element("section", "thread-view");
  const members = project.bots.map((id) => bots.find((bot) => bot.id === id) || { id, name: id });
  const nameOf = (id) => members.find((bot) => bot.id === id)?.name || id;
  const projectTasks = tasks?.length ? tasks : (project.tasks || []);
  const multiBot = members.length > 1;

  // Mutations report refusals to the persistent workspace notice so a poll
  // re-render cannot detach the message mid-flight.
  const act = async (control, operation, after) => {
    setDisabled(control, true);
    onError?.(null);
    try {
      await operation();
      after?.();
      await onRefresh();
    } catch (error) {
      onError?.(error);
    } finally {
      setDisabled(control, false);
    }
  };

  for (const session of project.botSessions || []) {
    if (!session.attention) continue;
    const bot = session.bot;
    const banner = element("div", "attention-banner");
    banner.append(element("strong", "", `Runtime attention · @${nameOf(bot)}`), element("p", "", session.attention));
    const retry = button("Retry knock", "secondary", () => act(retry, () => transport.resetKnock({ project: project.id, bot })));
    const restart = button("Fresh restart", "secondary", () => {
      if (window.confirm(`Start a fresh @${nameOf(bot)} session?`)) {
        act(restart, () => transport.projectRestart({ project: project.id, bot, confirm: true }));
      }
    });
    banner.append(button("Open terminal", "secondary", () => onTerminal(project.id, bot, nameOf(bot))), restart, retry);
    host.append(banner);
  }

  const asks = new Map((project.openAsks || []).map((ask) => [ask.seq, ask]));
  const wakes = new Map((project.openWakes || []).map((wake) => [wake.seq, wake]));

  const scroll = element("div", "thread-records");
  scroll.dataset.threadScroll = "1";
  if (!records.length) scroll.append(emptyThread(members));
  for (const record of records) {
    const content = record.content;
    const body = typeof content === "string" ? content : content?.text;
    const card = element("article", "record-card");
    card.dataset.seq = record.seq;
    const owner = record.author === "owner";
    const author = owner ? "You" : nameOf(record.author);
    const head = element("div", "record-head");
    head.append(element("span", `record-author${owner ? " is-owner" : ""}`, author));
    const mentions = content?.mentions || [];
    if (multiBot && mentions.length) {
      head.append(element("span", "record-route", mentions.map((id) => `@${nameOf(id)}`).join(" ")));
    }
    card.append(head);

    if (body) {
      const recordBody = element("div", "record-text");
      renderRichText(recordBody, body);
      card.append(recordBody);
    }
    const references = taskReferences(projectTasks, body, onTask);
    if (references) card.append(references);

    const ask = asks.get(record.seq);
    if (ask) {
      const box = element("div", "ask-card");
      const askHead = element("div", "ask-head");
      askHead.append(icon("alert", 15), element("strong", "", "Needs your answer"));
      box.append(askHead);
      const options = ask.options || [];
      if (options.length) {
        const grid = element("div", "ask-options");
        for (const [index, option] of options.entries()) {
          const text = typeof option === "string" ? option : option.label || option.text;
          if (!text) continue;
          const key = idempotency("ask-reply");
          grid.append(button(`${index + 1}. ${text}`, "ask-option", () => act(grid, () => transport.projectSend({
            project: project.id, text, to: [ask.author], replyTo: record.seq, idempotencyKey: key,
          }))));
        }
        box.append(grid);
      } else {
        box.append(button("Reply", "secondary", () => composer.replyTo(ask)));
      }
      card.append(box);
    } else if (mentions.includes("owner") && !owner) {
      card.append(element("p", "record-meta", "Answered"));
    }

    const wake = wakes.get(record.seq);
    if (wake) card.append(wakeCard(project.id, wake, act, onWakeTerminal));
    scroll.append(card);
  }

  for (const session of project.botSessions || []) {
    if (session.attention) continue;
    const state = session.status?.state || session.status;
    if (state !== "working" && !(session.unread > 0)) continue;
    const row = element("div", "thread-working");
    const text = state === "working" ? `@${nameOf(session.bot)} is working…` : `Waking @${nameOf(session.bot)}…`;
    row.append(element("span", "status-dot in-progress"), element("span", "", text));
    row.append(button("Open terminal", "thread-working-term", () => onTerminal(project.id, session.bot, nameOf(session.bot))));
    scroll.append(row);
  }
  host.append(scroll);

  const composer = projectComposer(project, members, act);
  const dock = element("div", "composer-dock");
  dock.append(composer.form);
  host.append(dock);
  return host;
}

function emptyThread(members) {
  const box = element("div", "thread-empty");
  const member = members.length === 1 ? members[0] : null;
  box.append(element("span", "thread-empty-avatar", member ? initials(member.name) : "T"));
  box.append(element("h2", "thread-empty-title", member ? `@${member.name}` : "Your team"));
  box.append(element("p", "muted", member
    ? `Send a message to start dispatching work with ${member.name}.`
    : "Send a message to start dispatching work."));
  return box;
}

// Match `#number` Task mentions while skipping common noise prefixes like `PR #1`.
function taskReferences(tasks, body, onTask) {
  const text = String(body || "");
  const numbers = new Set();
  for (const match of text.matchAll(/(?:^|[\s([{"'，。；：、])#(\d+)\b/g)) {
    const before = text.slice(Math.max(0, match.index - 12), match.index + 1).trimEnd();
    if (/(?:^|\b)(?:PR|pr|commit|step|line)$/i.test(before)) continue;
    numbers.add(Number(match[1]));
  }
  const matched = tasks.filter((task) => numbers.has(task.number));
  if (!matched.length) return null;
  const row = element("div", "record-tasks");
  for (const task of matched) {
    const reasons = (task.needsYou || []).map(reasonOf).filter(Boolean);
    const card = button("", `task-card${reasons.length ? " needs-you" : ""}`, () => onTask?.(task.id));
    card.dataset.taskId = task.id;
    const state = task.status || "todo";
    const active = task.workers?.active || 0;
    const note = task.statusNote || task.status_note;
    let subtitle = reasons.length ? needsYouLabel(reasons[0]) : (taskStatusLabels[state] || state);
    if (!reasons.length && active > 0) subtitle = `${active} running`;
    else if (!reasons.length && note) subtitle = note;
    const cardBody = element("span", "task-card-body");
    cardBody.append(element("span", "task-card-num", `#${task.number}`), element("span", "task-card-title", task.title), element("span", "task-card-sub", subtitle));
    const lead = element("span", "task-card-icon");
    lead.append(element("span", `status-dot ${reasons.length ? "needs-you" : state.replace("_", "-")}`));
    card.append(lead, cardBody, icon("chevron", 14));
    row.append(card);
  }
  return row;
}

function wakeCard(project, wake, act, onWakeTerminal) {
  const { schedule } = wake;
  const seconds = schedule?.seconds;
  const interval = seconds && seconds % 60 === 0 ? `${seconds / 60}m` : `${seconds}s`;
  const when = !schedule ? "Scheduled"
    : schedule.kind === "at" ? new Date(schedule.at).toLocaleString()
      : schedule.kind === "now" ? "Now" : `${schedule.kind} ${interval}`;
  const card = element("div", "wake-card");
  card.append(element("span", "wake-label", `Wake · ${when}${wake.dormant ? " · Dormant" : ""}`));
  if (wake.running?.name) {
    const term = button(">_", "terminal-trigger", () => onWakeTerminal(project, wake.seq, wake.running.occurrence));
    term.setAttribute("aria-label", "Open Wake terminal");
    card.append(term);
  }
  const key = idempotency("wake-cancel");
  const cancel = button("Cancel", "secondary", () => act(cancel,
    () => transport.wakeCancel({ project, wakeSeq: wake.seq, idempotencyKey: key })));
  cancel.setAttribute("aria-label", `Cancel Wake e${wake.seq}`);
  card.append(cancel);
  return card;
}

function projectComposer(project, members, act) {
  const { id } = project;
  if (!drafts.has(id)) drafts.set(id, { text: "", to: undefined, reply: undefined, key: null });
  const draft = drafts.get(id);
  const defaultBot = members[0]?.id || null;
  const multiBot = members.length > 1;
  if (draft.to && !members.some((bot) => bot.id === draft.to)) draft.to = undefined;
  const selected = () => (draft.to === undefined ? defaultBot : draft.to);
  const form = element("form", "project-composer");
  const input = element("textarea");
  input.name = "project_message";
  input.rows = 1;
  input.value = draft.text;
  input.placeholder = defaultBot ? `Message @${members[0].name}…` : "Message this Project…";
  input.setAttribute("aria-label", "Project message");
  input.setAttribute("aria-controls", "project-mentions");
  const resize = () => {
    input.style.height = "auto";
    input.style.height = `${Math.min(input.scrollHeight, 160)}px`;
  };
  const list = element("ul", "mention-list");
  list.id = "project-mentions";
  list.setAttribute("role", "listbox");
  list.hidden = true;
  const send = element("button", "primary", "Send");
  send.type = "submit";
  send.disabled = !input.value.trim();
  const putDraft = () => { draft.text = input.value; send.disabled = !draft.text.trim(); resize(); };

  const row = element("div", "composer-row");
  const recipient = element("div", "project-recipient");
  const showRecipient = () => {
    const activeId = selected();
    const activeBot = members.find((member) => member.id === activeId);
    input.placeholder = activeBot ? `Message @${activeBot.name}…` : "Quiet note (saved without waking)…";
    send.textContent = activeBot ? "Send" : "Save note";
    recipient.replaceChildren();
    if (draft.reply) recipient.append(element("span", "record-meta", "Replying"));
    if (!multiBot) return;
    for (const member of members) {
      const chip = button(`@${member.name}`, "composer-bot-chip", () => {
        draft.to = activeId === member.id ? null : member.id;
        showRecipient();
      });
      chip.dataset.botId = member.id;
      chip.setAttribute("aria-pressed", String(activeId === member.id));
      recipient.append(chip);
    }
    if (!activeId) recipient.append(element("span", "muted", "Quiet note"));
  };
  const suggestions = initMentionInput({
    input, list,
    candidates: () => members.map((bot) => ({ name: bot.name })),
    onChoose(name) { draft.to = members.find((bot) => bot.name === name)?.id; putDraft(); showRecipient(); },
  });
  input.addEventListener("keydown", (event) => {
    if (suggestions.keydown(event)) { event.stopPropagation(); return; }
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  input.addEventListener("input", putDraft);
  showRecipient();
  queueMicrotask(resize);
  const entry = element("div", "composer-entry");
  entry.append(input, list);
  row.append(recipient, send);
  form.append(entry, row);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (!text || send.disabled) return;
    const recipientId = selected();
    const signature = JSON.stringify([text, recipientId, draft.reply]);
    if (draft.signature !== signature || !draft.key) { draft.signature = signature; draft.key = idempotency("project-send"); }
    const key = draft.key;
    act(send, () => transport.projectSend({
      project: id, text, to: recipientId ? [recipientId] : undefined,
      quiet: !recipientId, replyTo: draft.reply, idempotencyKey: key,
    }), () => {
      if (draft.text === input.value && input.value.trim() === text && draft.key === key) {
        Object.assign(draft, { text: "", to: undefined, reply: undefined, key: null });
      }
    });
  });
  return {
    form,
    replyTo(ask) { draft.to = ask.author; draft.reply = ask.seq; showRecipient(); input.focus(); },
  };
}
