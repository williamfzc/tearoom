// Scheduled Wakes displayed under the desktop Project board.
// Uses the existing Project IPC operations and keeps per-Wake actions serialized.
import { useState } from "react";
import { transport } from "../../ipc/transport";
import type { BotSummary, ProjectWake } from "../../ipc/types";

function scheduleLabel(schedule: ProjectWake["schedule"]) {
  if (!schedule) return "wait";
  if (schedule.kind === "cron") return schedule.tz ? `cron ${schedule.cron} (${schedule.tz})` : `cron ${schedule.cron}`;
  if (schedule.kind === "every") return `every ${schedule.seconds}s`;
  if (schedule.kind === "at") return `at ${schedule.at}`;
  if (schedule.kind === "in") return `in ${schedule.seconds}s`;
  return "command wait";
}

function nextRunLabel(nextRun?: string | null) {
  if (!nextRun) return "";
  const timestamp = Date.parse(nextRun);
  if (Number.isNaN(timestamp)) return `next ${nextRun}`;
  const seconds = Math.max(0, Math.round((timestamp - Date.now()) / 1000));
  if (seconds < 60) return `next in ${seconds}s`;
  if (seconds < 3600) return `next in ${Math.ceil(seconds / 60)}m`;
  if (seconds < 86400) return `next in ${Math.ceil(seconds / 3600)}h`;
  return `next ${new Date(timestamp).toLocaleString()}`;
}

interface Props {
  project: string;
  wakes: ProjectWake[];
  bots: BotSummary[];
  onRefresh?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}

function WakeRow({ project, wake, bots, onRefresh, onError }: Omit<Props, "wakes"> & { wake: ProjectWake }) {
  const [busy, setBusy] = useState(false);
  const names = (wake.to ?? []).map((id) => `@${bots.find((bot) => bot.id === id)?.name ?? id}`).join(" ");
  const meta = [
    scheduleLabel(wake.schedule), names,
    wake.worker ? `worker (${wake.worker.notify || "on_failure"})` : "bot knock",
    wake.paused ? "paused" : nextRunLabel(wake.nextRun),
    wake.lastOutcome?.ending && `last ${wake.lastOutcome.ending}`,
  ].filter(Boolean).join(" · ");
  async function run(action: typeof transport.wakePause) {
    setBusy(true);
    try { await action({ project, wakeSeq: wake.seq }); await onRefresh?.(); }
    catch (error) { onError?.(error); }
    finally { setBusy(false); }
  }
  return <div className="task-row wake-row">
    <span className="task-row-main">
      <span className="task-row-line"><span className="task-row-num">e{wake.seq}</span>
        <span className="task-row-title">{wake.text || "Scheduled wake"}</span></span>
      <span className="task-row-note">{meta}</span>
    </span>
    <span className="head-actions">
      <button type="button" className="secondary" disabled={busy} onClick={() => void run(wake.paused ? transport.wakeResume : transport.wakePause)}>
        {wake.paused ? "Resume" : "Pause"}
      </button>
      <button type="button" className="secondary" disabled={busy} onClick={() => void run(transport.wakeTrigger)}>Run now</button>
      <button type="button" className="secondary" disabled={busy} onClick={() => void run(transport.wakeCancel)}>Cancel</button>
    </span>
  </div>;
}

export function ProjectWakes({ wakes, ...props }: Props) {
  const [open, setOpen] = useState(true);
  if (!wakes.length) return null;
  return <details className="task-group wake-group" open={open}
    onToggle={(event) => setOpen(event.currentTarget.open)}>
    <summary className="group-title">Wakes {wakes.length}</summary>
    <div className="task-group-body">{wakes.map((wake) => <WakeRow key={wake.seq} {...props} wake={wake} />)}</div>
  </details>;
}
