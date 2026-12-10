/**
 * One-shot Wait strip and inline creation form inside Task Side Peek.
 * Binds a time or command Wake directly to an in-progress Task.
 */
import { useState, type FormEvent } from "react";
import { idempotency, transport } from "../../ipc/transport";
import type { BotSummary, ProjectWake, TaskDetail, TaskSummary } from "../../ipc/types";
import { formatCommandArgv, parseCommandArgv, wakeNextRunLabel, wakeScheduleLabel } from "../../presentation";

interface Props {
  task: TaskSummary | TaskDetail;
  projectId?: string;
  waitingWake?: ProjectWake | null;
  bots: BotSummary[];
  adding: boolean;
  onCancelAdd: () => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onRefresh: () => Promise<unknown>;
  onError: (error: unknown | null) => void;
}

export function TaskWaitStrip({ task, projectId, waitingWake, bots, adding, onCancelAdd, onWakeTerminal, onRefresh, onError }: Props) {
  const defaultBot = bots.find((bot) => task.assignees.includes(bot.id))?.id || bots[0]?.id || "";
  const [mode, setMode] = useState<"time" | "command">("time");
  const [amount, setAmount] = useState("30");
  const [unit, setUnit] = useState<"minutes" | "hours">("minutes");
  const [command, setCommand] = useState("");
  const [text, setText] = useState("");
  const [botId, setBotId] = useState(defaultBot);
  const [busy, setBusy] = useState(false);
  const activeBotId = bots.some((bot) => bot.id === botId) ? botId : defaultBot;

  const act = async (op: () => Promise<unknown>) => {
    setBusy(true); onError(null);
    try { await op(); await onRefresh(); }
    catch (err) { onError(err); }
    finally { setBusy(false); }
  };

  if (waitingWake && projectId) {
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
            onClick={() => onWakeTerminal(projectId, waitingWake.seq, waitingWake.running!.occurrence)}>&gt;_</button>}
          <button type="button" className="secondary" disabled={busy}
            onClick={() => void act(() => transport.wakeTrigger({ project: projectId, wakeSeq: waitingWake.seq }))}>Run now</button>
          <button type="button" className="secondary" disabled={busy}
            onClick={() => void act(() => transport.wakeCancel({ project: projectId, wakeSeq: waitingWake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel wait</button>
        </div>
      </div>
    </div>;
  }

  if (!adding || !projectId) return null;

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!text.trim() || !activeBotId) return;
    let run: string[] | undefined;
    if (mode === "command") {
      try { run = parseCommandArgv(command); }
      catch (err) { onError(err); return; }
      if (!run.length) { onError("Command is required"); return; }
    }
    const inSecs = mode === "time" ? Math.max(1, Number(amount) || 0) * (unit === "hours" ? 3600 : 60) : undefined;
    await act(async () => {
      await transport.wakeCreate({
        project: projectId, task: task.id, text: text.trim(), to: [activeBotId],
        ...(inSecs ? { inSecs } : { run }),
        idempotencyKey: idempotency("task-wait"),
      });
      setText(""); setCommand(""); onCancelAdd();
    });
  };

  return <form className="worker-form task-wait-form" onSubmit={(e) => void submit(e)}>
    <div className="bot-fields-grid">
      <label className="bot-field"><span className="field-label">Wait for</span>
        <select className="text-input" value={mode} onChange={(e) => setMode(e.currentTarget.value as "time" | "command")}>
          <option value="time">Timer (reply / follow-up)</option><option value="command">Command exit</option>
        </select></label>
      <label className="bot-field"><span className="field-label">Wake Bot</span>
        <select className="text-input" value={activeBotId} onChange={(e) => setBotId(e.currentTarget.value)} required>
          {bots.map((bot) => <option key={bot.id} value={bot.id}>@{bot.name}</option>)}
        </select></label>
    </div>
    {mode === "time" ? <div className="bot-fields-grid">
      <label className="bot-field"><span className="field-label">After</span>
        <input className="text-input" type="number" min={1} value={amount} onChange={(e) => setAmount(e.currentTarget.value)} required /></label>
      <label className="bot-field"><span className="field-label">Unit</span>
        <select className="text-input" value={unit} onChange={(e) => setUnit(e.currentTarget.value as "minutes" | "hours")}>
          <option value="minutes">Minutes</option><option value="hours">Hours</option>
        </select></label>
    </div> : <label className="bot-field"><span className="field-label">Command</span>
      <input className="text-input mono" value={command} onChange={(e) => setCommand(e.currentTarget.value)} placeholder="./scripts/verify.sh" required /></label>}
    <label className="bot-field"><span className="field-label">Wait note</span>
      <input className="text-input" value={text} onChange={(e) => setText(e.currentTarget.value)}
        placeholder={mode === "time" ? "Check external reply" : "Wait for build script"} required /></label>
    <div className="inline-form">
      <button type="submit" className="primary" disabled={busy || !bots.length}>{busy ? "Saving…" : "Start wait"}</button>
      <button type="button" className="secondary" disabled={busy} onClick={onCancelAdd}>Cancel</button>
    </div>
  </form>;
}
