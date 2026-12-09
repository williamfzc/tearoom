// Active and settled Worker views for the Task Side Peek.
// Normal runs live in the Workers tab; only blocked/errored Workers surface above tabs.
import type { RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { agentDisplayName, formatDuration } from "../../presentation";
import { transport } from "../../ipc/transport";
import { LiveTime } from "../../components/LiveTime";
import { RichText } from "../../components/RichText";

const ACTIVE_STATES = new Set(["pending", "launching", "running"]);
const OUTCOMES: Record<string, string> = {
  done: "completed", failed: "failed", empty: "empty", canceled: "canceled", lost: "lost", unconfirmed: "unconfirmed",
};
type Content = Record<string, unknown>;
const contentOf = (record?: RecordDto): Content => !record || typeof record.content === "string" ? {} : record.content;

export function ActiveWorkers({ task, workers, onTerminal }: {
  task: TaskSummary | TaskDetail; workers: WorkerDto[];
  onTerminal(workerId: string, label: string): void;
  mutate?(operation: () => Promise<unknown>): Promise<boolean>;
}) {
  const active = workers.filter((worker) => ACTIVE_STATES.has(worker.state));
  if (!active.length) return null;
  const needs = (task.needsYou as Array<{ reason?: string; worker?: string; state?: string }>)
    .find((item) => item.reason === "blocked" && active.some((worker) => worker.id === item.worker));
  const blocked = active.find((worker) => ["blocked", "error"].includes(worker.panelStatus || ""));
  const blockedId = needs?.worker || blocked?.id;
  if (!blockedId) return null;
  const worker = active.find((item) => item.id === blockedId);
  const agent = agentDisplayName(worker?.command) || "worker";
  const label = needs?.state === "error" || blocked?.panelStatus === "error" ? "Worker terminal error" : "Blocked terminal";
  return <section className="active-workers is-needs">
    <div className="needs-strip active-worker-needs">
      <div className="needs-strip-info"><span className="needs-strip-text">Needs you · {label}</span></div>
      <button className="secondary" type="button" onClick={() => onTerminal(blockedId, `${agent} · ${blockedId}`)}>Open terminal</button>
    </div>
  </section>;
}

function settledDotTone(ending: string): string {
  if (ending === "done") return "is-ok";
  if (ending === "failed" || ending === "lost" || ending === "unconfirmed") return "is-danger";
  if (ending === "canceled" || ending === "empty") return "is-warn";
  return "";
}

export function TaskWorkers({ workers, records, onTerminal, mutate }: {
  workers: WorkerDto[]; records: RecordDto[];
  onTerminal(workerId: string, label: string): void;
  mutate(operation: () => Promise<unknown>): Promise<boolean>;
}) {
  if (!workers.length) return <section className="worker-list"><p className="muted timeline-empty">No Workers yet.</p></section>;
  const active = workers.filter((worker) => ACTIVE_STATES.has(worker.state));
  const settled = [...workers].reverse().filter((worker) => !ACTIVE_STATES.has(worker.state));
  const doneByWorker = new Map<string, Content>();
  const bySeq = new Map<number, Content>();
  for (const record of records) {
    const content = contentOf(record);
    bySeq.set(record.seq, content);
    if (content.type === "worker_done" && content.worker_id) doneByWorker.set(String(content.worker_id), content);
  }
  return <section className="worker-list">
    {active.map((worker) => {
      const agent = agentDisplayName(worker.command) || "worker";
      const started = worker.startedMs ?? (worker as WorkerDto & { started_ms?: number }).started_ms;
      const summary = worker.panelActivity || worker.prompt.split("\n").map((line) => line.trim()).find(Boolean) || worker.state;
      const stopRequested = Boolean((worker as WorkerDto & { stopRequested?: boolean }).stopRequested);
      return <div className="active-worker-row is-clickable" key={worker.id} data-worker-id={worker.id}
        onClick={() => onTerminal(worker.id, `${agent} · ${worker.id}`)}>
        <span className={`status-dot ${worker.state === "running" ? "is-running" : "is-pending"}`} aria-label={worker.state} />
        <span className="active-worker-name" title={worker.id}>{agent}</span>
        <span className="active-worker-summary" title={worker.prompt}>{summary}</span>
        {started != null && <LiveTime since={started} className="worker-duration" />}
        <button className="terminal-trigger" type="button" aria-label="Open Worker terminal"
          onClick={(event) => { event.stopPropagation(); onTerminal(worker.id, `${agent} · ${worker.id}`); }}>&gt;_</button>
        <button className="danger-btn" type="button" disabled={stopRequested}
          onClick={(event) => { event.stopPropagation(); void mutate(() => transport.workerStop({ worker: worker.id })); }}>Stop</button>
      </div>;
    })}
    {settled.map((worker) => {
      const agent = agentDisplayName(worker.command) || "worker";
      const done = doneByWorker.get(worker.id);
      const report = worker.resultSeq != null ? bySeq.get(worker.resultSeq) : undefined;
      const ending = String(done?.ending || worker.state || "settled");
      const outcome = OUTCOMES[ending] || ending;
      const duration = typeof done?.duration_ms === "number" ? formatDuration(0, done.duration_ms)
        : typeof worker.startedMs === "number" && typeof worker.finishedMs === "number" ? formatDuration(worker.startedMs, worker.finishedMs) : "";
      const tail = String(done?.diagnostic_tail || worker.diagnosticTail || "");
      const lastLine = tail.split("\n").map((line) => line.trim()).filter(Boolean).at(-1) || "";
      const reason = String(done?.error || lastLine).replace(/\s+/g, " ").slice(0, 180);
      const text = typeof done?.text === "string" ? done.text : typeof report?.text === "string" ? report.text : "";
      const verdict = text.trim().match(/^(pass|fail|approved|rejected)(?=\s*[:—-]|\s*$)/i)?.[1]?.toUpperCase();
      const exit = done?.exit_code ?? worker.exitCode;
      const signal = done?.signal ?? worker.signal;
      const diagnostics = [exit != null && `exit_code: ${String(exit)}`, signal && `signal: ${String(signal)}`, tail].filter(Boolean);
      return <details className={`worker-run-item is-ending-${ending}`} key={worker.id} data-worker-id={worker.id}>
        <summary>
          <span className={`status-dot ${settledDotTone(ending)}`.trim()} />
          <span className={`timeline-run-summary is-${ending}`}>{`${agent} run ${outcome}${duration ? ` · ${duration}` : ""}${ending !== "done" && reason ? ` — ${reason}` : ""}`}</span>
          {verdict && <span className={`timeline-verdict is-${verdict.toLowerCase()}`}>{verdict}</span>}
        </summary>
        <div className="worker-run-body">
          {worker.prompt && <div className="worker-run-prompt">{worker.prompt}</div>}
          {text && <RichText text={text} className="timeline-body" />}
          {diagnostics.length > 0 && <details className="diagnostic timeline-diagnostics"><summary>Diagnostics</summary><pre>{diagnostics.join("\n")}</pre></details>}
        </div>
      </details>;
    })}
  </section>;
}
