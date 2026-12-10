/**
 * Active Wait strip inside Task Side Peek.
 * Displays the time or command Wake bound to a Task with Run now / Cancel controls.
 */
import { useState } from "react";
import { idempotency, transport } from "../../ipc/transport";
import type { BotSummary, ProjectWake } from "../../ipc/types";
import { formatCommandArgv, wakeNextRunLabel, wakeScheduleLabel } from "../../presentation";
import { Icon } from "../../components/Icon";

interface Props {
  projectId?: string;
  waitingWake?: ProjectWake | null;
  bots: BotSummary[];
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh: () => Promise<unknown>;
  onError: (error: unknown | null) => void;
}

export function TaskWaitStrip({ projectId, waitingWake, bots, onWakeTerminal, onRefresh, onError }: Props) {
  const [busy, setBusy] = useState(false);
  if (!waitingWake || !projectId) return null;
  const act = async (op: () => Promise<unknown>) => {
    setBusy(true); onError(null);
    try { await op(); await onRefresh(); }
    catch (err) { onError(err); }
    finally { setBusy(false); }
  };
  const timing = wakeNextRunLabel(waitingWake.nextRun) || wakeScheduleLabel(waitingWake.schedule);
  const recipients = (waitingWake.to ?? []).map((id) => `@${bots.find((b) => b.id === id)?.name || id}`).join(", ");
  return <div className="wait-strip" data-wake-seq={waitingWake.seq}>
    <div className="wait-strip-head">
      <span className="wait-strip-badge">Waiting</span>
      <span className="wait-strip-title">{waitingWake.text || "Waiting"}</span>
      <span className="wait-strip-timing">{timing}</span>
    </div>
    <div className="wait-strip-foot">
      {(waitingWake.run?.command?.length || recipients) ? <div className="wait-strip-meta">
        {waitingWake.run?.command?.length ? <span className="mono">{formatCommandArgv(waitingWake.run.command)}</span> : null}
        {recipients && <span>Wakes {recipients}</span>}
      </div> : <span />}
      <div className="wait-strip-actions">
        {waitingWake.running?.name && onWakeTerminal && <button type="button" className="terminal-trigger" aria-label="Open Wait terminal"
          onClick={() => onWakeTerminal(projectId, waitingWake.seq, waitingWake.running!.occurrence)}><Icon name="terminal" size={14} /></button>}
        <button type="button" className="secondary" disabled={busy}
          onClick={() => void act(() => transport.wakeTrigger({ project: projectId, wakeSeq: waitingWake.seq }))}>Run now</button>
        <button type="button" className="secondary" disabled={busy}
          onClick={() => void act(() => transport.wakeCancel({ project: projectId, wakeSeq: waitingWake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel wait</button>
      </div>
    </div>
  </div>;
}
