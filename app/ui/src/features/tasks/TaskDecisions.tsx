// Open Task asks and their owner reply controls.
// The Task Record is answered through the same IPC mutation path as comments.
import { useState } from "react";
import type { BotSummary, OpenAsk, TaskDetail, TaskSummary } from "../../ipc/types";
import { idempotency, transport } from "../../ipc/transport";
import { Icon } from "../../components/Icon";

type DecisionTask = Pick<TaskSummary, "id" | "openAsks"> | Pick<TaskDetail, "id" | "openAsks">;
export function TaskDecisions({ task, bots, mutate }: { task: DecisionTask; bots: BotSummary[]; mutate(operation: () => Promise<unknown>): Promise<boolean> }) {
  if (!task.openAsks.length) return null;
  return <div className="task-decisions">{task.openAsks.map((ask) => <Decision key={ask.seq} ask={ask} task={task} bots={bots} mutate={mutate} />)}</div>;
}
function Decision({ ask, task, bots, mutate }: { ask: OpenAsk; task: DecisionTask; bots: BotSummary[]; mutate: (operation: () => Promise<unknown>) => Promise<boolean> }) {
  const [selected, setSelected] = useState("");
  const [custom, setCustom] = useState("");
  const [busy, setBusy] = useState(false);
  const asker = bots.find((bot) => bot.id === ask.author || bot.name === ask.author);
  const send = async (event: React.FormEvent) => {
    event.preventDefault();
    const text = selected === "__other__" || !ask.options.length ? custom.trim() : selected;
    if (!text) return;
    setBusy(true);
    const ok = await mutate(() => transport.taskNote({ task: task.id, text, to: asker ? [asker.id] : undefined, replyTo: ask.seq, idempotencyKey: idempotency(`ask-${ask.seq}`) }));
    setBusy(!ok);
  };
  return <section className="decision-card" data-seq={ask.seq} data-ask-seq={ask.seq}>
    <div className="decision-head"><span className="live-dot is-needs" aria-hidden="true" /><span className="decision-author">{ask.author === "owner" ? "You" : `@${asker?.name || ask.author}`}</span><span className="decision-tag">Needs you</span></div>
    {ask.text && <p className="decision-question">{ask.text}</p>}
    <form className="decision-form" onSubmit={send}><div className="decision-options">{ask.options.map((option) => <label className="decision-option" key={option}><input type="radio" name={`ask-${ask.seq}`} value={option} checked={selected === option} onChange={() => setSelected(option)} /><span>{option}</span></label>)}{ask.options.length > 0 && <label className="decision-option"><input type="radio" name={`ask-${ask.seq}`} value="__other__" checked={selected === "__other__"} onChange={() => setSelected("__other__")} /><span>Other…</span></label>}</div>
      {(selected === "__other__" || !ask.options.length) && <input className="text-input decision-other" aria-label="Custom decision reply" placeholder="Other reply…" value={custom} onChange={(event) => setCustom(event.target.value)} />}
      <div className="decision-actions"><button className="primary" type="submit" disabled={busy || !(selected === "__other__" || !ask.options.length ? custom.trim() : selected)}>{busy ? <span className="inline-loading is-button"><Icon name="spinner" size={13} className="spin-icon" />Sending…</span> : "Send reply"}</button></div></form>
  </section>;
}
