// Lightweight Wakes projection over Project Wake Records (cron/every/at/command waits).
import { transport } from "./transport.js";
import { element, formatRelativeTime } from "./ui.js";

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

export function renderProjectWakes(project, { onRefresh, onError }) {
  const wakes = project?.openWakes || [];
  if (!wakes.length) return null;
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
    const meta = [
      scheduleLabel(wake.schedule),
      wake.worker ? `worker (${wake.worker.notify || "on_failure"})` : "bot knock",
      wake.paused ? "paused" : wake.nextRun ? `next ${formatRelativeTime(wake.nextRun)}` : null,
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
