/**
 * Bot-owned standing Schedules modal in the Outside UI layer.
 * Lists, controls, inspects, and creates Wake routines on a Bot's direct project.
 */
import { useState, type FormEvent } from "react";
import { Icon } from "../../components/Icon";
import { Select } from "../../components/Select";
import { idempotency, transport } from "../../ipc/transport";
import type { HostKey } from "../../ipc/hosts";
import type { AgentDto, BotSummary, ProjectWake, WorkerPolicy } from "../../ipc/types";
import { formatCommandArgv, parseCommandArgv, wakeNextRunLabel, wakeScheduleLabel } from "../../presentation";

interface Props {
  bot: BotSummary;
  hostKey: HostKey;
  wakes: ProjectWake[];
  agents: AgentDto[];
  workerPolicy?: WorkerPolicy;
  onCancel: () => void;
  onWakeTerminal?: (project: string, seq: number, occurrence: number) => void;
  onChanged: () => Promise<unknown> | unknown;
}

const localTimezone = () => {
  try { return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"; } catch { return "UTC"; }
};

export function BotSchedulesModal({ bot, hostKey, wakes, agents, workerPolicy, onCancel, onWakeTerminal, onChanged }: Props) {
  const host = transport.forHost(hostKey);
  const workerAgents = workerPolicy
    ? workerPolicy.priority.flatMap((id) => {
      const agent = agents.find((item) => item.id === id && item.installed && workerPolicy.agents[id]?.allowed);
      return agent ? [agent] : [];
    })
    : agents.filter((agent) => agent.installed);
  const [creating, setCreating] = useState(false);
  const [busyKey, setBusyKey] = useState("");
  const [error, setError] = useState("");
  const [text, setText] = useState("");
  const [triggerKind, setTriggerKind] = useState<"cron" | "every" | "in">("cron");
  const [cron, setCron] = useState("0 9 * * *");
  const [tz, setTz] = useState(localTimezone);
  const [amount, setAmount] = useState("30");
  const [unit, setUnit] = useState<"minutes" | "hours">("minutes");
  const [targetKind, setTargetKind] = useState<"worker" | "bot">(workerAgents.length ? "worker" : "bot");
  const [workerAgent, setWorkerAgent] = useState(
    workerAgents[0]?.id || "",
  );
  const [workerModel, setWorkerModel] = useState("");
  const [workerPrompt, setWorkerPrompt] = useState("");
  const [notify, setNotify] = useState<"on_failure" | "always" | "never">("on_failure");
  const [precheckCmd, setPrecheckCmd] = useState("");
  const [when, setWhen] = useState<"failure" | "success">("failure");

  const runAction = async (key: string, op: () => Promise<unknown>) => {
    setBusyKey(key); setError("");
    try { await op(); await onChanged(); }
    catch (err) { setError(err instanceof Error ? err.message : String(err)); }
    finally { setBusyKey(""); }
  };

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!text.trim() || !bot.directProjectId) return;
    let run: string[] | undefined;
    try {
      if (precheckCmd.trim()) run = parseCommandArgv(precheckCmd);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      return;
    }
    const seconds = Math.max(1, Number(amount) || 0) * (unit === "hours" ? 3600 : 60);
    const payload = {
      project: bot.directProjectId,
      text: text.trim(),
      ...(triggerKind === "cron" ? { cron: cron.trim(), tz: tz.trim() || undefined }
        : triggerKind === "every" ? { every: Math.max(60, seconds) } : { inSecs: seconds }),
      ...(targetKind === "worker" ? {
        workerAgent: workerAgent || undefined,
        workerModel: workerModel.trim() || undefined,
        workerPrompt: workerPrompt.trim(),
        notify,
        to: [bot.id],
      } : { to: [bot.id] }),
      ...(run ? { run, ...(triggerKind !== "in" ? { when } : {}) } : {}),
      idempotencyKey: idempotency("wake-create"),
    };
    setBusyKey("create"); setError("");
    try {
      await host.wakeCreate(payload);
      await onChanged();
      setText(""); setWorkerPrompt(""); setPrecheckCmd(""); setCreating(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally { setBusyKey(""); }
  };

  return <div className="modal-form">
    <div className="modal-head">
      <h2>@{bot.name} · Schedules</h2>
      <div className="head-actions">
        {transport.supports("wake_create") && !creating && (
          <button type="button" className="primary" onClick={() => { setError(""); setCreating(true); }}>
            + New schedule
          </button>
        )}
        <button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><Icon name="close" size={15} /></button>
      </div>
    </div>
    {error && <p className="error" role="alert">{error}</p>}
    {creating ? <form className="worker-form" onSubmit={(e) => void submit(e)}>
      <label className="bot-field"><span className="field-label">Schedule name</span>
        <input className="text-input" value={text} onChange={(e) => setText(e.currentTarget.value)} placeholder="Daily repository summary" required /></label>
      <div className="bot-fields-grid">
        <div className="bot-field"><span className="field-label">Trigger</span>
          <Select className="text-input" aria-label="Trigger" value={triggerKind} onChange={(value) => setTriggerKind(value as "cron" | "every" | "in")}
            options={[{ value: "cron", label: "Cron schedule" }, { value: "every", label: "Every interval" }, { value: "in", label: "One-shot delay" }]} /></div>
        {triggerKind === "cron" ? <label className="bot-field"><span className="field-label">Cron expression</span>
          <input className="text-input mono" value={cron} onChange={(e) => setCron(e.currentTarget.value)} placeholder="0 9 * * *" required /></label>
          : <div className="bot-fields-grid"><label className="bot-field"><span className="field-label">{triggerKind === "in" ? "After" : "Every"}</span>
            <input className="text-input" type="number" min={1} value={amount} onChange={(e) => setAmount(e.currentTarget.value)} required /></label>
            <div className="bot-field"><span className="field-label">Unit</span>
              <Select className="text-input" aria-label="Unit" value={unit} onChange={(value) => setUnit(value as "minutes" | "hours")}
                options={[{ value: "minutes", label: "Minutes" }, { value: "hours", label: "Hours" }]} /></div></div>}
      </div>
      {triggerKind === "cron" && <label className="bot-field"><span className="field-label">Timezone</span>
        <input className="text-input mono" value={tz} onChange={(e) => setTz(e.currentTarget.value)} placeholder="Asia/Shanghai" /></label>}
      <div className="bot-fields-grid">
        <div className="bot-field"><span className="field-label">Action</span>
          <Select className="text-input" aria-label="Action" value={targetKind} onChange={(value) => setTargetKind(value as "worker" | "bot")}
            options={[...(workerAgents.length > 0 ? [{ value: "worker", label: "Isolated Worker" }] : []), { value: "bot", label: `Wake @${bot.name}` }]} /></div>
        {targetKind === "worker" && <div className="bot-field"><span className="field-label">Worker Agent</span>
          <Select className="text-input" aria-label="Worker Agent" value={workerAgent} onChange={setWorkerAgent}
            options={workerAgents.map((agent) => ({ value: agent.id, label: agent.name }))} /></div>}
      </div>
      {targetKind === "worker" && <>
        <div className="bot-fields-grid">
          <label className="bot-field"><span className="field-label">Model (optional)</span>
            <input className="text-input mono" value={workerModel} onChange={(e) => setWorkerModel(e.currentTarget.value)} placeholder="Agent default" /></label>
          <div className="bot-field"><span className="field-label">Notify @{bot.name}</span>
            <Select className="text-input" aria-label={`Notify @${bot.name}`} value={notify} onChange={(value) => setNotify(value as "on_failure" | "always" | "never")}
              options={[{ value: "on_failure", label: "On failure only" }, { value: "always", label: "Always" }, { value: "never", label: "Never (silent)" }]} /></div>
        </div>
        <label className="bot-field"><span className="field-label">Worker prompt</span>
          <textarea className="text-area" value={workerPrompt} onChange={(e) => setWorkerPrompt(e.currentTarget.value)} placeholder="Summarize recent changes and check open blockers." required /></label>
      </>}
      <details className="onboarding-advanced"><summary>Precheck command (optional)</summary>
        <div className="bot-fields-grid">
          <label className="bot-field"><span className="field-label">Command</span>
            <input className="text-input mono" value={precheckCmd} onChange={(e) => setPrecheckCmd(e.currentTarget.value)} placeholder="scripts/check.sh" /></label>
          {triggerKind !== "in" && <div className="bot-field"><span className="field-label">Fire when</span>
            <Select className="text-input" aria-label="Fire when" value={when} onChange={(value) => setWhen(value as "failure" | "success")}
              options={[{ value: "failure", label: "Command fails" }, { value: "success", label: "Command succeeds" }]} /></div>}
        </div>
      </details>
      <div className="inline-form modal-actions">
        <button type="button" className="secondary" onClick={() => setCreating(false)}>Cancel</button>
        <button type="submit" className="primary" disabled={busyKey === "create"}>{busyKey === "create" ? "Saving…" : "Save schedule"}</button>
      </div>
    </form> : wakes.length ? <div className="schedule-list">
      {wakes.map((wake) => {
        const status = wake.paused ? "Paused" : wake.running ? "Running" : wakeNextRunLabel(wake.nextRun) || "Open";
        const target = wake.worker ? `Isolated Worker · notify ${wake.worker.notify || "on_failure"}` : `Wake @${bot.name}`;
        const summary = [wakeScheduleLabel(wake.schedule), target, wake.lastOutcome?.ending && `last ${wake.lastOutcome.ending}`].filter(Boolean).join(" · ");
        const hasDetail = Boolean(wake.worker?.prompt || wake.run?.command?.length || wake.lastOutcome?.tail);
        return <article key={wake.seq} className="schedule-card">
          <div className="schedule-head">
            <span className="task-row-num">e{wake.seq}</span>
            <strong className="schedule-title">{wake.text || "Scheduled wake"}</strong>
            {wake.running?.name && onWakeTerminal ? (
              <button type="button" data-drawer-trigger className="schedule-status is-clickable"
                aria-label={`Open Wake e${wake.seq} terminal`} title={`Open Wake e${wake.seq} terminal`}
                onClick={() => { onCancel(); onWakeTerminal(bot.directProjectId, wake.seq, wake.running!.occurrence); }}>
                <span className="live-dot is-working" aria-hidden="true" /><span>{status}</span><Icon name="terminal" size={13} className="direct-cue" />
              </button>
            ) : <span className="schedule-status">{wake.running && <span className="live-dot is-working" aria-hidden="true" />}{status}</span>}
          </div>
          <div className="schedule-meta">{summary}</div>
          {hasDetail && <details className="schedule-details">
            <summary>Details &amp; last output</summary>
            {wake.run?.command?.length ? <p className="mono">{formatCommandArgv(wake.run.command)}{wake.when ? ` (when ${wake.when})` : ""}</p> : null}
            {wake.worker?.prompt && <p className="muted">{wake.worker.prompt}</p>}
            {wake.lastOutcome?.tail && <pre className="schedule-tail">{wake.lastOutcome.tail}</pre>}
          </details>}
          <div className="schedule-actions">
            <button type="button" className="secondary" disabled={Boolean(busyKey)}
              onClick={() => void runAction(`${wake.seq}:toggle`, () => (wake.paused ? host.wakeResume : host.wakePause)({ project: bot.directProjectId, wakeSeq: wake.seq }))}>
              {wake.paused ? "Resume" : "Pause"}
            </button>
            <button type="button" className="secondary" disabled={Boolean(busyKey)}
              onClick={() => void runAction(`${wake.seq}:run`, () => host.wakeTrigger({ project: bot.directProjectId, wakeSeq: wake.seq }))}>Run now</button>
            <button type="button" className="secondary" disabled={Boolean(busyKey)}
              onClick={() => void runAction(`${wake.seq}:cancel`, () => host.wakeCancel({ project: bot.directProjectId, wakeSeq: wake.seq, idempotencyKey: idempotency("wake-cancel") }))}>Cancel</button>
          </div>
        </article>;
      })}
    </div> : <div className="schedule-empty">
      <p className="muted">No standing schedules on @{bot.name} yet.</p>
      <p className="helper-text">Create a cron or interval schedule to run an isolated Worker or wake @{bot.name} on a clock.</p>
    </div>}
  </div>;
}
