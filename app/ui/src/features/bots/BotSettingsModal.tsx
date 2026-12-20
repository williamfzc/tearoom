/**
 * Bot settings modal: edits its Agent contract and confirms Bot deletion.
 * The modal shell owns focus; the shared Bot form owns submission.
 */
import { useEffect, useState } from "react";
import { Icon } from "../../components/Icon";
import { BotForm } from "./BotForm";
import { transport } from "../../ipc/transport";
import type { HostKey } from "../../ipc/hosts";
import type { AgentDto, BotSummary } from "../../ipc/types";

export interface BotSettingsModalProps {
  bot: BotSummary;
  hostKey: HostKey;
  onSaved: (id: string) => Promise<void> | void;
  onDeleted: (id: string) => Promise<void> | void;
  onCancel: () => void;
}

export function BotSettingsModal({ bot, hostKey, onSaved, onDeleted, onCancel }: BotSettingsModalProps) {
  const [form, setForm] = useState<{ agents: AgentDto[]; soul: string } | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setForm(null);
    setError("");
    const host = transport.forHost(hostKey);
    void Promise.all([
      host.agents(),
      host.botRead({ bot: bot.id, path: "SOUL.md" }),
    ]).then(([agentResult, soulResult]) => {
      if (!active) return;
      setForm({ agents: agentResult.agents || [], soul: soulResult.content || "" });
    }).catch((reason: unknown) => {
      if (active) setError(reason instanceof Error ? reason.message : String(reason));
    });
    return () => { active = false; };
  }, [bot.id, hostKey, attempt]);
  return <div className="view-scroll"><div className="panel-box bot-settings-modal">
    <div className="modal-head"><h2>{bot.name} · Settings</h2><button autoFocus type="button" className="icon-button" aria-label="Close settings" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <div className="bot-settings-body">{form ? <BotForm mode="edit" bot={bot} hostKey={hostKey} agents={form.agents} initialSoul={form.soul} submitLabel="Save" focusOnMount={false} onCancel={onCancel}
      onSubmit={async ({ name, command, soul: nextSoul }) => { await transport.forHost(hostKey).botUpdate({ bot: bot.id, name, command, soul: nextSoul || undefined }); await onSaved(bot.id); return "Saved."; }}
      onDelete={async () => { await transport.forHost(hostKey).botDelete({ bot: bot.id, confirm: true }); await onDeleted(bot.id); }} />
      : error ? <><p className="error" role="alert">{error}</p><button type="button" className="secondary" onClick={() => setAttempt((value) => value + 1)}>Retry</button></>
        : <p className="inline-loading" role="status">Loading Bot settings…</p>}
    </div>
  </div></div>;
}
