// Scheduled Wakes displayed under the desktop Project board.
// Supports compact countdown rows, hover controls, and inline Project schedule creation.
import { useState, type FormEvent } from "react";
import { Icon } from "../../components/Icon";
import { Select } from "../../components/Select";
import { idempotency, transport } from "../../ipc/transport";
import type { BotSummary, ProjectWake } from "../../ipc/types";
import { wakeNextRunLabel, wakeScheduleLabel } from "../../presentation";

interface Props {
  project: string;
  projectBots?: string[];
  wakes: ProjectWake[];
  bots: BotSummary[];
  creating?: boolean;
  onStartCreate?: () => void;
  onStopCreate?: () => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh?: () => Promise<unknown> | void;
  onError?: (error: unknown) => void;
}

const localTimezone = () => {
  try { return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"; } catch { return "UTC"; }
};

function WakeRow({ project, wake, bots, onWakeTerminal, onRefresh, onError }: Pick<Props, "project" | "bots" | "onWakeTerminal" | "onRefresh" | "onError"> & { wake: ProjectWake }) {
  const [busy, setBusy] = useState(false);
  const names = (wake.to ?? []).map((id) => `@${bots.find((bot) => bot.id === id)?.name ?? id}`).join(" ");
  const schedule = wakeScheduleLabel(wake.schedule);
  const nextLabel = wake.paused ? "Paused" : wakeNextRunLabel(wake.nextRun);
  const detail = [
    schedule, names,
    wake.worker ? `worker (${wake.worker.notify || "on_failure"})` : "",
    wake.lastOutcome?.ending && `last ${wake.lastOutcome.ending}`,
  ].filter(Boolean).join(" · ");
  async function run(action: typeof transport.wakePause) {
    setBusy(true);
    try { await action({ project, wakeSeq: wake.seq }); await onRefresh?.(); }
    catch (error) { onError?.(error); }
    finally { setBusy(false); }
  }
  const mainBody = (
    <span className="task-row-line">
      {wake.running?.name && <span className="live-dot is-working" aria-hidden="true" />}
      <span className="task-row-title">{wake.text || "Scheduled wake"}</span>
      {wake.running?.name && onWakeTerminal && <Icon name="terminal" size={13} className="direct-cue" />}
    </span>
  );
  return <div className={`task-row wake-row${wake.paused ? " is-paused" : ""}`} title={detail || undefined}>
    <span className="task-row-glyph wake-row-glyph" aria-hidden="true">
      <Icon name="clock" size={14} />
    </span>
    {wake.running?.name && onWakeTerminal ? (
      <button type="button" data-drawer-trigger className="task-row-main wake-row-trigger"
        aria-label={`Open Wake e${wake.seq} terminal`} title={`Open Wake e${wake.seq} terminal`}
        onClick={() => onWakeTerminal(project, wake.seq, wake.running!.occurrence)}>{mainBody}</button>
    ) : <span className="task-row-main">{mainBody}</span>}
    <span className="wake-row-side">
      <span className="wake-row-next">{nextLabel || schedule}</span>
      <span className="head-actions wake-row-actions">
        <button type="button" className="secondary" disabled={busy} onClick={() => void run(wake.paused ? transport.wakeResume : transport.wakePause)}>
          {wake.paused ? "Resume" : "Pause"}
        </button>
        <button type="button" className="secondary" disabled={busy} onClick={() => void run(transport.wakeTrigger)}>Run now</button>
        <button type="button" className="secondary" disabled={busy} onClick={() => void run(transport.wakeCancel)}>Cancel</button>
      </span>
    </span>
  </div>;
}

function InlineWakeForm({ project, projectBots = [], bots, onCancel, onRefresh, onError }: {
  project: string; projectBots?: string[]; bots: BotSummary[];
  onCancel: () => void; onRefresh?: () => Promise<unknown> | void; onError?: (error: unknown) => void;
}) {
  const defaultBot = projectBots[0] || bots[0]?.id || "";
  const [text, setText] = useState("");
  const [cron, setCron] = useState("0 9 * * *");
  const [tz, setTz] = useState(localTimezone);
  const [botId, setBotId] = useState(defaultBot);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!text.trim() || !cron.trim() || !botId) return;
    setBusy(true); setError("");
    try {
      if (!projectBots.includes(botId)) {
        await transport.projectUpdate({ project, addBots: [botId] });
      }
      await transport.wakeCreate({
        project,
        text: text.trim(),
        cron: cron.trim(),
        tz: tz.trim() || undefined,
        to: [botId],
        idempotencyKey: idempotency("wake-create"),
      });
      await onRefresh?.();
      onCancel();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      onError?.(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="wake-inline-form" onSubmit={(e) => void submit(e)}>
      <div className="wake-inline-fields">
        <input className="text-input wake-inline-title" value={text} onChange={(e) => setText(e.currentTarget.value)}
          placeholder="Schedule name (e.g. Daily 09:30 health check)" aria-label="Schedule name" required autoFocus />
        <input className="text-input mono wake-inline-cron" value={cron} onChange={(e) => setCron(e.currentTarget.value)}
          placeholder="0 9 * * *" aria-label="Cron expression" required />
        <input className="text-input mono wake-inline-tz" value={tz} onChange={(e) => setTz(e.currentTarget.value)}
          placeholder="Asia/Shanghai" aria-label="Timezone" />
        {bots.length > 0 && (
          <Select className="text-input wake-inline-bot" aria-label="Target Bot" value={botId} onChange={setBotId}
            options={bots.map((bot) => ({ value: bot.id, label: `@${bot.name}` }))} />
        )}
      </div>
      {error && <p className="field-error" role="alert">{error}</p>}
      <div className="modal-actions">
        <button type="button" className="secondary" disabled={busy} onClick={onCancel}>Cancel</button>
        <button type="submit" className="primary" disabled={busy || !botId || !text.trim() || !cron.trim()}>
          {busy ? "Adding…" : "Add schedule"}
        </button>
      </div>
    </form>
  );
}

export function ProjectWakes({ wakes, projectBots, creating = false, onStartCreate, onStopCreate, ...props }: Props) {
  const [open, setOpen] = useState(true);
  const [localCreating, setLocalCreating] = useState(false);
  const canCreate = transport.supports("wake_create");
  const showForm = canCreate && (creating || localCreating);
  const projectWakes = wakes.filter((wake) => !wake.task);
  if (!projectWakes.length && !showForm) return null;
  const startCreate = () => {
    setOpen(true);
    if (onStartCreate) onStartCreate();
    else setLocalCreating(true);
  };
  const stopCreate = () => {
    setLocalCreating(false);
    onStopCreate?.();
  };
  return <details className="task-group wake-group" open={open || showForm}
    onToggle={(event) => setOpen(event.currentTarget.open)}>
    <summary className="group-title wake-group-title">
      <span>Schedules {projectWakes.length}</span>
      <span className="wake-group-controls">
        {canCreate && !showForm && props.bots.length > 0 && (
          <button type="button" className="wake-add-btn" aria-label="Add schedule" title="Add schedule"
            onClick={(event) => { event.preventDefault(); event.stopPropagation(); startCreate(); }}>
            <Icon name="plus" size={13} />
          </button>
        )}
        <Icon name="chevron" size={14} className="disclosure-chevron" />
      </span>
    </summary>
    <div className="task-group-body">
      {showForm && (
        <InlineWakeForm project={props.project} projectBots={projectBots} bots={props.bots}
          onCancel={stopCreate} onRefresh={props.onRefresh} onError={props.onError} />
      )}
      {projectWakes.map((wake) => <WakeRow key={wake.seq} {...props} wake={wake} />)}
    </div>
  </details>;
}
