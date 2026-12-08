// Lightweight Wakes projection over Project Wake Records (cron/every/at/command waits).
import { transport } from "./src/ipc/transport.ts";
import { element } from "./ui.js";

const btn = (text, cls, action) => {
  const b = element("button", cls, text);
  b.type = "button";
  b.addEventListener("click", action);
  return b;
};

function scheduleLabel(schedule) {
  if (!schedule) return "wait";
  if (schedule.kind === "cron") return schedule.tz ? `cron ${schedule.cron} (${schedule.tz})` : `cron ${schedule.cron}`;
  if (schedule.kind === "every") return `every ${schedule.seconds}s`;
  if (schedule.kind === "at") return `at ${schedule.at}`;
  if (schedule.kind === "in") return `in ${schedule.seconds}s`;
  return "command wait";
}

function nextRunLabel(nextRun) {
  if (!nextRun) return "";
  const timestamp = Date.parse(nextRun);
  if (Number.isNaN(timestamp)) return `next ${nextRun}`;
  const seconds = Math.max(0, Math.round((timestamp - Date.now()) / 1000));
  if (seconds < 60) return `next in ${seconds}s`;
  if (seconds < 3600) return `next in ${Math.ceil(seconds / 60)}m`;
  if (seconds < 86400) return `next in ${Math.ceil(seconds / 3600)}h`;
  return `next ${new Date(timestamp).toLocaleString()}`;
}

export function renderProjectWakes(project, { bots = [], onRefresh, onError }) {
  const wakes = project?.openWakes || [];
  if (!wakes.length) return null;
  const botName = (id) => bots.find((b) => b.id === id)?.name || id;
  const details = element("details", "task-group wake-group");
  details.open = true;
  details.append(element("summary", "group-title", `Wakes ${wakes.length}`));
  const body = element("div", "task-group-body");
  for (const wake of wakes) {
    const row = element("div", "task-row wake-row");
    const main = element("span", "task-row-main");
    const head = element("span", "task-row-line");
    head.append(
      element("span", "task-row-num", `e${wake.seq}`),
      element("span", "task-row-title", wake.text || "Scheduled wake"),
    );
    const toNames = (wake.to || []).map((id) => `@${botName(id)}`).join(" ");
    const meta = [
      scheduleLabel(wake.schedule),
      toNames || null,
      wake.worker ? `worker (${wake.worker.notify || "on_failure"})` : "bot knock",
      wake.paused ? "paused" : nextRunLabel(wake.nextRun),
      wake.lastOutcome?.ending ? `last ${wake.lastOutcome.ending}` : null,
    ].filter(Boolean).join(" · ");
    main.append(head, element("span", "task-row-note", meta));
    const controls = element("span", "head-actions");
    const run = (fn) => async (ev) => {
      ev.stopPropagation();
      try { await fn(); await onRefresh?.(); } catch (err) { onError?.(err); }
    };
    controls.append(
      btn(wake.paused ? "Resume" : "Pause", "secondary", run(() =>
        (wake.paused ? transport.wakeResume : transport.wakePause)({ project: project.id, wakeSeq: wake.seq })
      )),
      btn("Run now", "secondary", run(() => transport.wakeTrigger({ project: project.id, wakeSeq: wake.seq }))),
      btn("Cancel", "secondary", run(() => transport.wakeCancel({ project: project.id, wakeSeq: wake.seq }))),
    );
    row.append(main, controls);
    body.append(row);
  }
  details.append(body);
  return details;
}
