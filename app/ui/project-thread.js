// Direct Chat thread: conversation stream, live Bot working status, Asks, Wakes, and docked composer.
import { botLiveState, liveDot } from "./live-state.js";
import { renderAttachmentLinks } from "./attachments.js";
import { projectComposer } from "./project-message-composer.js";
import { jumpToRecord, replyReference } from "./reply.js";
import { idempotency, transport } from "./src/ipc/transport.ts";
import { element, formatClockTime, formatFullTime, icon, initials, needsYouLabel, renderRichText, taskStatusLabels } from "./ui.js";

const expandedPlans = new Set();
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
  const projectTasks = tasks.length ? tasks : (project.tasks || []);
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
    const retry = button("Retry delivery", session.live ? "secondary" : "primary", () => act(retry, () => transport.resetKnock({ project: project.id, bot })));
    const restart = button("Fresh restart", "secondary", () => {
      if (window.confirm(`Replace @${nameOf(bot)}’s session? It starts again when there is unread work.`)) {
        act(restart, () => transport.projectRestart({ project: project.id, bot, confirm: true }));
      }
    });
    const actions = [button("Open terminal", session.live ? "primary" : "secondary", () => onTerminal(project.id, bot, nameOf(bot))), restart];
    banner.append(...(session.live ? [...actions, retry] : [retry, ...actions]));
    host.append(banner);
  }

  const asks = new Map((project.openAsks || []).map((ask) => [ask.seq, ask]));
  const wakes = new Map((project.openWakes || []).map((wake) => [wake.seq, wake]));
  const composer = projectComposer(project, members, act);
  const dock = element("div", "composer-dock");
  dock.append(composer.form);
  const questions = element("section", "thread-questions");
  questions.setAttribute("aria-label", "Needs your answer");
  const recordsById = new Map(records.map((record) => [record.seq, record]));
  const scroll = element("div", "thread-records");
  scroll.dataset.threadScroll = "1";
  if (!records.length) scroll.append(emptyThread(members));
  for (const record of records) {
    const content = record.content;
    const body = typeof content === "string" ? content : content?.text;
    if (content?.type === "session_reset") {
      const divider = element("div", "session-reset-divider");
      divider.dataset.seq = record.seq;
      divider.dataset.sessionResetBot = content.bot || "";
      divider.setAttribute("aria-label", "New session");
      const label = multiBot && content.bot ? `New session · ${nameOf(content.bot)}` : "New session";
      divider.append(element("span", "", label));
      if (record.at) divider.title = formatFullTime(record.at);
      scroll.append(divider);
      continue;
    }
    const card = element("article", "record-card");
    card.dataset.seq = record.seq;
    const isPlan = Boolean(body && /^##\s+Plan\b/.test(body.trimStart()));
    const owner = record.author === "owner";
    const author = owner ? "You" : nameOf(record.author);
    const head = element("span", "record-head");
    head.append(element("span", `record-author${owner ? " is-owner" : ""}`, author));
    const mentions = content?.mentions || [];
    if (multiBot && mentions.length) {
      head.append(element("span", "record-route", mentions.map((id) => `@${nameOf(id)}`).join(" ")));
    }
    if (record.at) {
      const time = element("span", "record-time", formatClockTime(record.at));
      time.title = formatFullTime(record.at);
      head.append(time);
    }
    if (content?.reply_to) {
      head.append(replyReference(content.reply_to, recordsById.get(content.reply_to),
        () => jumpToRecord(host, content.reply_to)));
    }
    const details = isPlan ? element("details", "record-plan") : null;
    if (details) {
      const key = `${project.id}:${record.seq}`;
      details.open = expandedPlans.has(key);
      details.addEventListener("toggle", () => {
        if (details.open) expandedPlans.add(key);
        else expandedPlans.delete(key);
      });
      const summary = element("summary");
      head.insertBefore(element("span", "record-meta", "Plan"), head.firstChild);
      summary.append(head);
      details.append(summary);
      card.append(details);
    } else card.append(head);

    if (body) {
      const recordBody = element("div", "record-text");
      renderRichText(recordBody, body);
      (details || card).append(recordBody);
    }
    const attachmentLinks = renderAttachmentLinks("project", project.id, content?.attachments);
    if (attachmentLinks) (details || card).append(attachmentLinks);
    const references = taskReferences(projectTasks, body, onTask);

    const ask = asks.get(record.seq);
    if (ask) {
      const box = element("div", "ask-card");
      box.dataset.seq = record.seq;
      const heading = element("strong", "ask-head");
      heading.append(icon("alert", 15), document.createTextNode("Needs your answer"));
      const question = element("div", "record-text ask-question");
      renderRichText(question, ask.text || body || "");
      box.append(heading, question);
      const options = Array.isArray(ask.options) ? ask.options : [];
      if (options.length) {
        const grid = element("div", "ask-options");
        for (const option of options) {
          const text = typeof option === "string" ? option : option?.label || option?.text;
          if (!text) continue;
          const key = idempotency("ask-reply");
          grid.append(button(text, "ask-option", () => act(grid, () => transport.projectSend({
            project: project.id, text, to: [ask.author], replyTo: record.seq, idempotencyKey: key,
          }))));
        }
        box.append(grid);
      }
      box.append(button(options.length ? "Write a reply" : "Reply", "primary", () => composer.replyTo(record, author)));
      if (references) box.append(references);
      questions.append(box);
      continue;
    }
    if (!isPlan && !wakes.has(record.seq) && body) {
      head.append(button("Reply", "record-reply-action", () => composer.replyTo(record, author)));
    }
    if (references) (details || card).append(references);
    if (content?.ask && typeof content.ask === "object" && mentions.includes("owner") && !owner) {
      card.append(element("p", "record-meta", "Answered"));
    }

    const wake = wakes.get(record.seq);
    if (wake) card.append(wakeCard(project.id, wake, act, onWakeTerminal));
    scroll.append(card);
  }

  for (const session of project.botSessions || []) {
    if (session.attention) continue;
    const live = botLiveState({ status: session.status, activity: session.activity, unread: session.unread }, session);
    if (!live.live) continue;
    const row = element("div", `live-activity-card thread-working is-${live.tone}`);
    const label = live.tone === "needs"
      ? `@${nameOf(session.bot)} is waiting for input`
      : live.tone === "working" ? `@${nameOf(session.bot)} is working` : `Waking @${nameOf(session.bot)}…`;
    const main = element("div", "live-activity-main");
    main.append(element("span", "live-activity-label", label));
    if (live.detail) main.append(element("span", "live-activity-detail", live.detail));
    row.append(
      liveDot(live.tone),
      main,
      button("Open terminal", "thread-working-term", () => onTerminal(project.id, session.bot, nameOf(session.bot))),
    );
    scroll.append(row);
  }
  if (questions.childElementCount) scroll.append(questions);
  host.append(scroll);
  host.append(dock);
  return host;
}

function emptyThread(members) {
  const box = element("div", "thread-empty");
  const member = members.length === 1 ? members[0] : null;
  box.append(element("span", "thread-empty-avatar", member ? initials(member.name) : "T"));
  box.append(element("h2", "thread-empty-title", member ? `@${member.name}` : "Your team"));
  box.append(element("p", "muted", "Send a message to start."));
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
