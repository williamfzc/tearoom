// Causal Task timeline event renderers: day-grouped HH:MM audit stream with
// exact woke badges, collapsible Worker prompts, and live running Worker cards.
import { ACTIVE_WORKER_STATES, liveElapsed, statePill, workerStateInfo } from "./live-state.js";
import { renderAttachmentLinks } from "./attachments.js";
import { replyReference } from "./reply.js";
import { transport } from "./transport.js";
import {
  agentDisplayName, element, formatClockTime, formatDayLabel, formatDuration,
  formatFullTime, initials, renderRichText, taskStatusLabels,
} from "./ui.js";

const botName = (bots, id) => bots.find((b) => b.id === id)?.name || id;
const actorLabel = (bots, author) => {
  if (author === "owner") return "You";
  if (author === "tearoom") return "Tearoom";
  return `@${botName(bots, author)}`;
};
const firstLine = (text) => String(text || "").split("\n").map((s) => s.trim()).find(Boolean) || "";
const expandedMessages = new Set();
const stampNode = (iso) => {
  const node = element("span", "timeline-time", formatClockTime(iso));
  if (iso) node.title = formatFullTime(iso);
  return node;
};
const wokeBadge = (bots, ids, label = "Woke") => {
  if (!Array.isArray(ids) || !ids.length) return null;
  const names = ids.map((id) => `@${botName(bots, id)}`).join(", ");
  return element("span", "timeline-woke", `→ ${label} ${names}`);
};
const agentOf = (cmd, worker) => agentDisplayName(cmd || worker?.command) || "worker";
const reviewLabel = (text) => {
  const match = String(text || "").trim().match(/^(pass|fail|approved|rejected)(?=\s*[:—-]|\s*$)/i);
  return match ? match[1].toUpperCase() : "";
};

function compactEvent(rec, dotClass, text, extraNodes = []) {
  const row = element("div", "timeline-event");
  row.dataset.seq = String(rec.seq);
  row.append(element("span", `timeline-dot ${dotClass}`.trim()), element("span", "timeline-event-text", text));
  for (const node of extraNodes) if (node) row.append(node);
  row.append(stampNode(rec.at));
  return row;
}

function renderTaskUpdated(rec, c, bots) {
  const parts = [];
  const handoffIds = Array.isArray(c.handoff) ? c.handoff : [];
  if (c.title?.to) parts.push(`renamed to “${c.title.to}”`);
  if (c.description_changed) parts.push("updated criteria");
  const assigned = (c.assigned || []).filter((id) => !handoffIds.includes(id));
  if (assigned.length) {
    parts.push(`assigned ${assigned.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  }
  if (Array.isArray(c.unassigned) && c.unassigned.length) {
    parts.push(`unassigned ${c.unassigned.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  }
  if (Array.isArray(c.tags_added) && c.tags_added.length) parts.push(`+${c.tags_added.join(" +")}`);
  if (Array.isArray(c.tags_removed) && c.tags_removed.length) parts.push(`-${c.tags_removed.join(" -")}`);
  if (handoffIds.length) {
    parts.push(`handed off to ${handoffIds.map((id) => `@${botName(bots, id)}`).join(", ")}`);
  }
  return compactEvent(rec, "", `${actorLabel(bots, rec.author)} ${parts.join(" · ") || "updated Task"}`, [wokeBadge(bots, c.woke, "Handoff queued for")]);
}

function renderTaskStatus(rec, c, bots) {
  const from = c.from ? `${taskStatusLabels[c.from] || c.from} → ` : "";
  const to = taskStatusLabels[c.to] || c.to || "updated";
  const reason = c.text ? ` · ${c.text}` : "";
  const prefix = c.wake_seq
    ? `Wake e${c.wake_seq}${c.wake_occurrence ? `#${c.wake_occurrence}` : ""}`
    : actorLabel(bots, rec.author);
  const extras = [wokeBadge(bots, c.woke)];
  if (Array.isArray(c.stopped_workers) && c.stopped_workers.length) {
    extras.push(element("span", "timeline-meta-chip", `Stopped ${c.stopped_workers.length} worker`));
  }
  if (c.canceled_wake) extras.push(element("span", "timeline-meta-chip", `Canceled Wake e${c.canceled_wake}`));
  return compactEvent(rec, c.to === "delivered" ? "is-ok" : "", `${prefix} moved ${from}${to}${reason}`, extras);
}

function renderWorkerSpawn(rec, c, bots, workerById) {
  const w = workerById.get(c.worker_id);
  const agent = agentOf(c.command, w);
  const by = c.wake_seq
    ? `Wake e${c.wake_seq}${c.wake_occurrence ? `#${c.wake_occurrence}` : ""}`
    : actorLabel(bots, rec.author);
  const item = element("article", "timeline-item is-worker");
  item.dataset.seq = String(rec.seq);
  const head = element("div", "timeline-head");
  head.append(element("span", "timeline-author", `${by} spawned ${agent}`), element("span", "timeline-reply", c.worker_id || ""));
  if (c.notify && c.notify !== "always") head.append(element("span", "timeline-quiet", `notify: ${c.notify}`));
  head.append(stampNode(rec.at));
  item.append(head);
  if (c.prompt) {
    const details = element("details", "timeline-prompt");
    details.append(element("summary", "", firstLine(c.prompt) || "View prompt"));
    const body = element("div", "timeline-body");
    renderRichText(body, c.prompt);
    details.append(body);
    item.append(details);
  }
  return item;
}

function renderWorkerDone(rec, c, bots, workerById) {
  const w = workerById.get(c.worker_id);
  const agent = agentOf(c.command, w);
  const ending = c.ending || c.state || "settled";
  const item = element("article", `timeline-item is-worker is-ending-${ending}`);
  item.dataset.seq = String(rec.seq);
  const head = element("div", "timeline-head");
  head.append(
    element("span", "timeline-author", `${agent} (${c.worker_id || "worker"})`),
    element("span", `timeline-outcome is-${ending}`, {
      done: "Completed", failed: "Failed", canceled: "Canceled", lost: "Needs review",
    }[ending] || ending),
  );
  if (typeof c.duration_ms === "number") head.append(element("span", "timeline-meta-chip", formatDuration(0, c.duration_ms)));
  if (c.exit_code != null) head.append(element("span", "timeline-meta-chip", `exit ${c.exit_code}`));
  const woke = wokeBadge(bots, c.woke);
  if (woke) head.append(woke);
  else if (c.notify_suppressed) head.append(element("span", "timeline-quiet", `Quiet (${c.notify_suppressed})`));
  head.append(stampNode(rec.at));
  item.append(head);
  const text = c.text || "";
  if (text) {
    const verdict = reviewLabel(text);
    const result = element("div", "timeline-result-label", verdict ? "Verdict" : "Worker result");
    if (verdict) result.append(element("span", `timeline-verdict is-${verdict.toLowerCase()}`, verdict));
    const body = element("div", "timeline-body");
    renderRichText(body, text);
    item.append(result, body);
  } else if (c.diagnostic_tail || w?.diagnostic_tail || w?.error) {
    const tail = c.diagnostic_tail || w?.diagnostic_tail || w?.error;
    const raw = element("details", "diagnostic");
    raw.append(element("summary", "", "Diagnostic output"), element("pre", "", tail));
    item.append(raw);
  }
  return item;
}

export function renderRecordNode(rec, bots, workerById, replyContext = {}, taskId = null) {
  const c = rec.content || {};
  const kind = c?.type;
  if (kind === "task_created") {
    const who = Array.isArray(c.assignees) && c.assignees.length
      ? ` · assigned ${c.assignees.map((id) => `@${botName(bots, id)}`).join(", ")}`
      : "";
    return compactEvent(rec, "", `${actorLabel(bots, rec.author)} created Task${who}`, [wokeBadge(bots, c.woke, "Handoff queued for")]);
  }
  if (kind === "task_updated") return renderTaskUpdated(rec, c, bots);
  if (kind === "task_status") return renderTaskStatus(rec, c, bots);
  if (kind === "worker_policy_denied") {
    return compactEvent(rec, "is-warn", `Worker blocked by policy: ${c.reason || c.requested || "not allowed"}`);
  }
  if (kind === "worker_spawn") return renderWorkerSpawn(rec, c, bots, workerById);
  if (kind === "worker_started") {
    const agent = agentOf(c.command, workerById.get(c.worker_id));
    const wait = c.queue_wait_ms >= 1000 ? ` after ${formatDuration(0, c.queue_wait_ms)} queued` : "";
    return compactEvent(rec, "is-running", `${agent} (${c.worker_id || "worker"}) started${wait}`);
  }
  if (kind === "worker_stop_requested") {
    const agent = agentOf(c.command, workerById.get(c.worker_id));
    const why = c.reason ? ` · ${c.reason}` : "";
    return compactEvent(rec, "is-warn", `${actorLabel(bots, rec.author)} stopped ${agent} (${c.worker_id || "worker"})${why}`);
  }
  if (kind === "worker_done") return renderWorkerDone(rec, c, bots, workerById);

  const owner = rec.author === "owner";
  const item = element("article", `timeline-item ${kind === "worker_report" ? "is-worker" : "timeline-message"}${owner ? " is-owner" : ""}`);
  item.dataset.seq = String(rec.seq);
  const head = element("div", "timeline-head");
  const who = kind === "worker_report"
    ? `Report · ${agentOf(null, workerById.get(c.worker_id))} (${c.worker_id || rec.author})`
    : actorLabel(bots, rec.author);
  if (kind !== "worker_report") {
    const avatar = element("span", "timeline-avatar", initials(who.replace(/^@/, "")));
    avatar.setAttribute("aria-hidden", "true");
    head.append(avatar);
  }
  head.append(element("span", "timeline-author", who));
  if (Array.isArray(c.mentions) && c.mentions.length) {
    head.append(element("span", "timeline-route", c.mentions.map((id) => `@${botName(bots, id)}`).join(" ")));
  }
  if (c.reply_to) {
    head.append(replyReference(c.reply_to, replyContext.recordsById?.get(c.reply_to),
      () => replyContext.onJump?.(c.reply_to)));
  }
  if (kind !== "worker_report" && c.text && replyContext.onReply) {
    const reply = element("button", "timeline-reply-action", "Reply");
    reply.type = "button";
    reply.addEventListener("click", () => replyContext.onReply(rec));
    head.append(reply);
  }
  const woke = wokeBadge(bots, c.woke);
  if (woke) head.append(woke);
  head.append(stampNode(rec.at));
  item.append(head);
  const text = typeof c === "string" ? c : (c.text || c.note || "");
  if (text) {
    const body = element("div", "timeline-body");
    if (!owner && typeof text === "string" && (text.length > 300 || text.split("\n").length > 5)) {
      const key = `${rec.scope_id || rec.scope}:${rec.seq}`;
      const details = element("details", "timeline-message-details");
      details.open = expandedMessages.has(key);
      details.append(element("summary", null, "Show details"));
      const full = element("div", "timeline-message-full");
      renderRichText(full, text);
      details.append(full);
      details.addEventListener("toggle", () => {
        if (details.open) expandedMessages.add(key);
        else expandedMessages.delete(key);
      });
      body.append(element("p", "timeline-excerpt", firstLine(text)), details);
    } else {
      renderRichText(body, text);
    }
    item.append(body);
  }
  const attachmentLinks = taskId && renderAttachmentLinks("task", taskId, c.attachments);
  if (attachmentLinks) item.append(attachmentLinks);
  return item;
}

export function renderLiveWorkersStrip(workers, onTerminal, mutate) {
  const live = workers.filter((w) => ACTIVE_WORKER_STATES.has(w.state));
  if (!live.length) return null;
  const anyNeeds = live.some((w) => ["blocked", "error"].includes(w.panelStatus));
  const box = element("div", `live-activity-card timeline-live ${anyNeeds ? "is-needs" : "is-working"}`);
  for (const w of live) {
    const row = element("div", "timeline-live-row");
    const info = workerStateInfo(w);
    const agent = agentOf(w.command, w);
    const act = w.panelActivity || firstLine(w.prompt) || "";
    const elapsed = liveElapsed(w.started_ms ?? w.startedMs, "timeline-time");
    row.append(
      statePill(info.tone, info.label, { compact: true }),
      element("span", "timeline-live-text", act ? `${agent} · ${act}` : agent),
    );
    if (elapsed) row.append(elapsed);
    if (onTerminal) {
      const btn = element("button", "terminal-trigger", ">_");
      btn.type = "button";
      btn.setAttribute("aria-label", "Open Worker terminal");
      btn.addEventListener("click", () => onTerminal(w.id, `${agent} · ${w.id}`));
      row.append(btn);
    }
    if (mutate && !w.stop_requested) {
      const stop = element("button", "danger-btn", "Stop");
      stop.type = "button";
      stop.addEventListener("click", async () => {
        stop.disabled = true;
        if (!await mutate(() => transport.workerStop({ worker: w.id }))) stop.disabled = false;
      });
      row.append(stop);
    }
    box.append(row);
  }
  return box;
}

export function dayKey(iso) {
  return formatDayLabel(iso);
}
