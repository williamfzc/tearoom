// Project Thread: the owner's conversation with the Project's Bots, its asks,
// Wakes, Task references, and the docked composer.
import { initMentionInput } from "./mention.js";
import { idempotency, transport } from "./transport.js";
import { element, icon, initials, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";

const drafts = new Map();

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  if (action) node.addEventListener("click", action);
  return node;
}

export function renderProjectThread(project, records, { bots, onTask, onTerminal, onWakeTerminal, onRefresh, onError }) {
  const host = element("section", "thread-view");
  const members = project.bots.map((id) => bots.find((bot) => bot.id === id) || { id, name: id });
  const nameOf = (id) => members.find((bot) => bot.id === id)?.name || id;
  // Mutations report refusals to the persistent workspace notice so a poll
  // re-render cannot detach the message mid-flight.
  const act = async (control, operation, after) => {
    control.disabled = true;
    onError?.(null);
    try {
      await operation();
      after?.();
      await onRefresh();
    } catch (error) {
      onError?.(error);
    } finally {
      control.disabled = false;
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
  const replies = new Map(records.flatMap((record) => record.author === "owner" && record.content?.reply_to
    ? [[record.content.reply_to, record.seq]] : []));
  const scroll = element("div", "thread-records");
  if (!records.length) scroll.append(emptyThread(members));
  for (const record of records) {
    const card = element("article", "record-card");
    card.dataset.seq = record.seq;
    const content = record.content;
    const body = typeof content === "string" ? content : content?.text;
    const owner = record.author === "owner";
    const author = owner ? "You" : nameOf(record.author);
    const head = element("div", "record-head");
    const avatar = element("span", `record-avatar ${owner ? "owner" : "bot"}`);
    if (owner) avatar.append(icon("person", 14));
    else avatar.append(document.createTextNode(initials(author)));
    head.append(avatar, element("span", "record-author", author), element("span", "record-meta", `e${record.seq}`));
    card.append(head);
    if (content?.mentions?.length) card.append(element("div", "record-route", content.mentions.map((id) => `@${nameOf(id)}`).join(" ")));
    if (body) {
      const recordBody = element("div", "record-text");
      renderRichText(recordBody, body);
      card.append(recordBody);
    }
    const references = taskReferences(project, body, onTask);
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
    } else if (content?.mentions?.includes("owner") && record.author !== "owner") {
      card.append(element("p", "record-meta", replies.has(record.seq) ? `Answered in e${replies.get(record.seq)}` : "Answered"));
    }
    const wake = wakes.get(record.seq);
    if (wake) card.append(wakeCard(project.id, wake, act, onWakeTerminal));
    else if (content?.wake) card.append(element("p", "record-meta", "Wake ended"));
    scroll.append(card);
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
  const avatar = element("span", "thread-empty-avatar", member ? initials(member.name) : "T");
  box.append(avatar, element("h2", "thread-empty-title", member ? `@${member.name}` : "Your team"));
  box.append(element("p", "muted", member
    ? `This is your direct conversation with ${member.name}. Send a message to start.`
    : "Send a message to start the conversation."));
  return box;
}

// A Bot-created Task is reachable from the message that names it: any `#number`
// in the Record body that resolves to a Task becomes an inline Task card.
function taskReferences(project, body, onTask) {
  const numbers = new Set([...String(body || "").matchAll(/#(\d+)/g)].map((match) => Number(match[1])));
  const tasks = (project.tasks || []).filter((task) => numbers.has(task.number));
  if (!tasks.length) return null;
  const row = element("div", "record-tasks");
  for (const task of tasks) {
    const card = button("", "task-card", () => onTask?.(task.id));
    card.dataset.taskId = task.id;
    const reasons = task.needsYou || [];
    const state = task.status || "todo";
    const subtitle = reasons.length ? needsYouLabel(typeof reasons[0] === "string" ? reasons[0] : reasons[0].reason) : (taskStatusLabels[state] || state);
    const body = element("span", "task-card-body");
    body.append(element("strong", "task-card-title", `#${task.number} ${task.title}`), element("span", "task-card-sub", subtitle));
    card.append(element("span", "task-card-icon"), body, icon("chevron", 14));
    card.firstElementChild.append(icon("file", 16));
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
  card.append(element("strong", "", `Wake · ${when}`));
  if (wake.dormant) card.append(element("p", "", "Dormant"));
  if (wake.running?.name) {
    card.append(button(">_", "terminal-trigger", () => onWakeTerminal(project, wake.seq, wake.running.occurrence)));
    card.lastElementChild.setAttribute("aria-label", "Open Wake terminal");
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
  const defaultBot = members.length === 1 ? members[0].id : null;
  if (draft.to && !members.some((bot) => bot.id === draft.to)) draft.to = undefined;
  const selected = () => (draft.to === undefined ? defaultBot : draft.to);
  const form = element("form", "project-composer");
  const input = element("textarea");
  input.name = "project_message";
  input.rows = 2;
  input.value = draft.text;
  input.placeholder = defaultBot ? `Message @${members[0].name}…` : "Message this Project…";
  input.setAttribute("aria-label", "Project message");
  input.setAttribute("aria-controls", "project-mentions");
  const list = element("ul", "mention-list");
  list.id = "project-mentions";
  list.setAttribute("role", "listbox");
  list.hidden = true;
  const send = element("button", "primary", "Send");
  send.type = "submit";
  send.disabled = !input.value.trim();
  const putDraft = () => {
    draft.text = input.value;
    send.disabled = !draft.text.trim();
  };
  const row = element("div", "composer-row");
  const recipient = element("div", "project-recipient");
  const showRecipient = () => {
    const bot = members.find((member) => member.id === selected());
    recipient.replaceChildren();
    if (draft.reply) recipient.append(element("span", "record-meta", `Reply to e${draft.reply}`));
    if (bot) {
      recipient.append(element("span", "recipient-chip", `@${bot.name}`));
      const clear = button("×", "icon-button", () => { draft.to = null; draft.reply = undefined; showRecipient(); });
      clear.setAttribute("aria-label", "Send a quiet note");
      recipient.append(clear);
    } else {
      recipient.append(element("span", "muted", "Quiet note"));
      if (members.length) recipient.append(button("@", "icon-button", () => suggestions.open()));
    }
  };
  const suggestions = initMentionInput({
    input, list,
    candidates: () => members.map((bot) => ({ name: bot.name })),
    onChoose(name) {
      draft.to = members.find((bot) => bot.name === name)?.id;
      putDraft();
      showRecipient();
    },
  });
  input.addEventListener("keydown", (event) => {
    if (suggestions.keydown(event)) {
      event.stopPropagation();
      return;
    }
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  input.addEventListener("input", putDraft);
  showRecipient();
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
    if (draft.signature !== signature || !draft.key) {
      draft.signature = signature;
      draft.key = idempotency("project-send");
    }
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
    replyTo(ask) {
      draft.to = ask.author;
      draft.reply = ask.seq;
      showRecipient();
      input.focus();
    },
  };
}
