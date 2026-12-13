// Active and settled Worker views for the Task Side Peek.
// Normal runs live in the Workers tab; only blocked/errored Workers surface above tabs.
import type { RecordDto, TaskDetail, TaskSummary, WorkerDto } from "../../ipc/types";
import { agentDisplayName, formatDuration } from "../../presentation";
import { transport } from "../../ipc/transport";
import { LiveTime } from "../../components/LiveTime";
import { LiveActivityStream } from "../../components/LiveActivityStream";
import { Icon } from "../../components/Icon";
import { RichText } from "../../components/RichText";
import { parseBotCommand } from "../bots/botCommands";

const ACTIVE_STATES = new Set(["pending", "launching", "running"]);
const OUTCOMES: Record<string, string> = {
  done: "completed", failed: "failed", empty: "empty", canceled: "canceled", lost: "lost", unconfirmed: "unconfirmed",
};
type Content = Record<string, unknown>;
const contentOf = (record?: RecordDto): Content => !record || typeof record.content === "string" ? {} : record.content;

export function ActiveWorkers({ task, workers, onTerminal }: {
  task: TaskSummary | TaskDetail; workers: WorkerDto[];
  onTerminal?(workerId: string, label: string): void;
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
      {onTerminal ? <button className="secondary" type="button" data-drawer-trigger onClick={() => onTerminal(blockedId, `${agent} · ${blockedId}`)}>Open terminal</button>
        : <span>Open the terminal on the desktop.</span>}
    </div>
  </section>;
}

function settledDotTone(ending: string): string {
  if (ending === "done") return "is-ok";
  if (ending === "failed" || ending === "lost" || ending === "unconfirmed") return "is-danger";
  return "is-off";
}

export function TaskWorkers({ workers, records, onTerminal, mutate }: {
  workers: WorkerDto[]; records: RecordDto[];
  onTerminal?(workerId: string, label: string): void;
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
  const promptOf = (worker: WorkerDto): string => {
    const spawn = bySeq.get(worker.prompt_seq);
    return spawn && typeof spawn.prompt === "string" ? spawn.prompt : "";
  };
  return <section className="worker-list">
    {active.map((worker) => {
      const agent = agentDisplayName(worker.command) || "worker";
      const model = parseBotCommand(worker.command).model;
      const prompt = promptOf(worker);
      const firstPromptLine = prompt.split("\n").map((line) => line.trim()).find(Boolean) || "";
      const liveActivity = (worker.panelActivity || "").trim()
        || (worker.state === "launching" ? "Launching…" : worker.state === "pending" ? "Queued" : "");
      const details = <>
        <span className="worker-row-meta">
          <span className={`live-dot ${worker.state === "running" ? "is-working" : "is-waking"}`} role="img" aria-label={worker.state} />
          <span className="active-worker-name" title={worker.id}>{agent}</span>
          {model && <span className="worker-model" title={model}>{model}</span>}
          <span className="worker-meta-seq">{worker.prompt_seq ? `e${worker.prompt_seq}` : ""}</span>
          {worker.started_ms != null && <LiveTime since={worker.started_ms} className="worker-duration" />}
          {onTerminal && <Icon name="terminal" size={13} className="direct-cue" />}
        </span>
        <span className="worker-row-lines">
          <span className="active-worker-goal active-worker-summary" title={prompt || undefined}>{firstPromptLine || worker.id}</span>
          {(liveActivity || worker.panelActivityTrail?.length) && <LiveActivityStream trail={worker.panelActivityTrail} detail={liveActivity} compact />}
        </span>
      </>;
      return <div className={`active-worker-row${onTerminal ? " is-clickable" : ""}`} key={worker.id} data-worker-id={worker.id}>
        <div className="worker-row-head">
          {onTerminal ? <button type="button" data-drawer-trigger className="worker-row-trigger"
            aria-label={`Open ${agent} worker terminal`} title={`Open ${agent} worker terminal`}
            onClick={() => onTerminal(worker.id, `${agent} · ${worker.id}`)}>{details}</button>
            : <div className="worker-row-trigger">{details}</div>}
          <span className="worker-row-actions">
            <button className="danger-btn" type="button" disabled={worker.stop_requested}
              onClick={() => void mutate(() => transport.workerStop({ worker: worker.id }))}>Stop</button>
          </span>
        </div>
      </div>;
    })}
    {settled.map((worker) => {
      const agent = agentDisplayName(worker.command) || "worker";
      const model = parseBotCommand(worker.command).model;
      const done = doneByWorker.get(worker.id);
      const report = worker.result_seq != null ? bySeq.get(worker.result_seq) : undefined;
      const prompt = promptOf(worker);
      const ending = String(done?.ending || worker.state || "settled");
      const outcome = OUTCOMES[ending] || ending;
      const duration = typeof done?.duration_ms === "number" ? formatDuration(0, done.duration_ms)
        : typeof worker.started_ms === "number" && typeof worker.finished_ms === "number"
          ? formatDuration(worker.started_ms, worker.finished_ms) : "";
      const tail = String(done?.diagnostic_tail || worker.diagnostic_tail || "");
      const lastLine = tail.split("\n").map((line) => line.trim()).filter(Boolean).at(-1) || "";
      const reason = String(done?.error || lastLine).replace(/\s+/g, " ").slice(0, 180);
      const text = typeof done?.text === "string" ? done.text : typeof report?.text === "string" ? report.text : "";
      const verdict = text.trim().match(/^(pass|fail|approved|rejected)(?=\s*[:—-]|\s*$)/i)?.[1]?.toUpperCase();
      const anchorSeq = worker.result_seq ?? worker.prompt_seq;
      const metaAnchor = [model, anchorSeq ? `e${anchorSeq}` : ""].filter(Boolean).join(" · ");
      const exit = done?.exit_code ?? worker.exit_code;
      const signal = done?.signal ?? worker.signal;
      const diagnostics = [exit != null && `exit_code: ${String(exit)}`, signal != null && `signal: ${String(signal)}`, tail].filter(Boolean);
      return <details className={`worker-run-item is-ending-${ending}`} key={worker.id} data-worker-id={worker.id}>
        <summary>
          <span className={`live-dot ${settledDotTone(ending)}`} />
          <span className={`timeline-run-summary is-${ending}`}>{`${agent} run ${outcome}${duration ? ` · ${duration}` : ""}${ending !== "done" && reason ? ` — ${reason}` : ""}`}</span>
          {verdict && <span className={`timeline-verdict is-${verdict.toLowerCase()}`}>{verdict}</span>}
          {metaAnchor && <span className="worker-meta-anchor">{metaAnchor}</span>}
        </summary>
        <div className="worker-run-body">
          {prompt && <div className="worker-run-prompt">{prompt}</div>}
          {text && <RichText text={text} className="timeline-body" />}
          {diagnostics.length > 0 && <details className="diagnostic timeline-diagnostics"><summary>Diagnostics</summary><pre>{diagnostics.join("\n")}</pre></details>}
        </div>
      </details>;
    })}
  </section>;
}
