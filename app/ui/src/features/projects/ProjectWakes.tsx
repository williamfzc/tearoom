// Scheduled Wakes displayed under the desktop Project board.
// Uses the existing Project IPC operations and keeps per-Wake actions serialized.
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { transport } from "../../ipc/transport";
import type { BotSummary, ProjectWake } from "../../ipc/types";
import { wakeNextRunLabel, wakeScheduleLabel } from "../../presentation";

interface Props {
  project: string;
  wakes: ProjectWake[];
  bots: BotSummary[];
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}

function WakeRow({ project, wake, bots, onWakeTerminal, onRefresh, onError }: Omit<Props, "wakes"> & { wake: ProjectWake }) {
  const [busy, setBusy] = useState(false);
  const names = (wake.to ?? []).map((id) => `@${bots.find((bot) => bot.id === id)?.name ?? id}`).join(" ");
  const meta = [
    wakeScheduleLabel(wake.schedule), names,
    wake.worker ? `worker (${wake.worker.notify || "on_failure"})` : "bot knock",
    wake.paused ? "paused" : wakeNextRunLabel(wake.nextRun),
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
      {wake.running?.name && onWakeTerminal && <button type="button" className="terminal-trigger" aria-label="Open Wake terminal"
        onClick={() => onWakeTerminal(project, wake.seq, wake.running!.occurrence)}><Icon name="terminal" size={14} /></button>}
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
  const projectWakes = wakes.filter((wake) => !wake.task);
  if (!projectWakes.length) return null;
  return <details className="task-group wake-group" open={open}
    onToggle={(event) => setOpen(event.currentTarget.open)}>
    <summary className="group-title"><span>Wakes {projectWakes.length}</span><Icon name="chevron" size={14} className="disclosure-chevron" /></summary>
    <div className="task-group-body">{projectWakes.map((wake) => <WakeRow key={wake.seq} {...props} wake={wake} />)}</div>
  </details>;
}
