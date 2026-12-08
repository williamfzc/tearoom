// Active Worker status and controls at the top of a Task Side Peek.
// Settled Worker details remain in Activity records.
import type { TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { agentDisplayName } from "../../presentation";
import { transport } from "../../ipc/transport";
import { LiveTime } from "../../components/LiveTime";

export function ActiveWorkers({ task, workers, onTerminal, mutate }: {
  task: TaskSummary | TaskDetail; workers: WorkerDto[];
  onTerminal(workerId: string, label: string): void;
  mutate(operation: () => Promise<unknown>): Promise<boolean>;
}) {
  const active = workers.filter((worker) => ["pending", "launching", "running"].includes(worker.state));
  if (!active.length) return null;
  const needs = (task.needsYou as Array<{reason?: string; worker?: string; state?: string}>).find((item) => item.reason === "blocked" && active.some((worker) => worker.id === item.worker));
  const blocked = active.find((worker) => ["blocked", "error"].includes(worker.panelStatus || ""));
  const blockedId = needs?.worker || blocked?.id;
  return <section className={`active-workers${blockedId ? " is-needs" : ""}`}>{active.map((worker) => {
    const agent = agentDisplayName(worker.command) || "worker";
    const started = worker.startedMs ?? (worker as WorkerDto & {started_ms?: number}).started_ms;
    return <div className="active-worker-row" key={worker.id} data-worker-id={worker.id}>
      <span className={`status-dot ${worker.state === "running" ? "is-running" : "is-pending"}`} aria-label={worker.state} />
      <span className="active-worker-name" title={worker.id}>{agent}</span>
      <span className="active-worker-summary" title={worker.prompt}>{worker.panelActivity || worker.prompt.split("\n").map((line) => line.trim()).find(Boolean) || worker.state}</span>
      {started != null && <LiveTime since={started} className="worker-duration" />}
      <button className="terminal-trigger" type="button" aria-label="Open Worker terminal" onClick={() => onTerminal(worker.id, `${agent} · ${worker.id}`)}>&gt;_</button>
      <button className="danger-btn" type="button" disabled={Boolean((worker as WorkerDto & {stopRequested?: boolean}).stopRequested)} onClick={() => void mutate(() => transport.workerStop({ worker: worker.id }))}>Stop</button>
    </div>;
  })}{blockedId && <div className="needs-strip active-worker-needs"><div className="needs-strip-info"><span className="needs-strip-text">Needs you · {needs?.state === "error" || blocked?.panelStatus === "error" ? "Worker terminal error" : "Blocked terminal"}</span></div><button className="secondary" type="button" onClick={() => { const worker = active.find((item) => item.id === blockedId); const agent = agentDisplayName(worker?.command) || "worker"; onTerminal(blockedId, `${agent} · ${blockedId}`); }}>Open terminal</button></div>}</section>;
}
