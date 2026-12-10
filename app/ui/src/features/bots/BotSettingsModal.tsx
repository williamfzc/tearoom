/**
 * Bot settings modal: edits its Agent contract and confirms Bot deletion.
 * The modal shell owns focus; the shared Bot form owns submission.
 */
import { useEffect, useState } from "react";
import { Icon } from "../../components/Icon";
import { BotForm } from "./BotForm";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary } from "../../ipc/types";

export interface BotSettingsModalProps {
  bot: BotSummary;
  agents?: AgentDto[];
  onSaved: (id: string) => Promise<void> | void;
  onDeleted: (id: string) => Promise<void> | void;
  onCancel: () => void;
}

export function BotSettingsModal({ bot, agents: suppliedAgents = [], onSaved, onDeleted, onCancel }: BotSettingsModalProps) {
  const [agents, setAgents] = useState(suppliedAgents);
  const [soul, setSoul] = useState("");
  useEffect(() => {
    let active = true;
    void Promise.all([
      suppliedAgents.length ? Promise.resolve({ agents: suppliedAgents }) : transport.agents().catch(() => ({ agents: [] as AgentDto[] })),
      transport.botRead({ bot: bot.id, path: "SOUL.md" }).catch(() => ({ content: "" })),
    ]).then(([agentResult, soulResult]) => {
      if (!active) return;
      setAgents(agentResult.agents || []);
      setSoul(soulResult.content || "");
    });
    return () => { active = false; };
  }, [bot.id, suppliedAgents]);
  return <div className="view-scroll"><div className="panel-box bot-settings-modal">
    <div className="modal-head"><h1 className="room-title">{bot.name} · Settings</h1><button autoFocus type="button" className="icon-button" aria-label="Close settings" onClick={onCancel}><Icon name="close" size={15} /></button></div>
    <div className="bot-settings-body"><BotForm key={`${bot.id}:${soul}`} mode="edit" bot={bot} agents={agents} initialSoul={soul} submitLabel="Save" focusOnMount={false} onCancel={onCancel}
      onSubmit={async ({ name, command, soul: nextSoul }) => { await transport.botUpdate({ bot: bot.id, name, command, soul: nextSoul || undefined }); await onSaved(bot.id); return "Saved."; }}
      onDelete={async () => { await transport.botDelete({ bot: bot.id, confirm: true }); await onDeleted(bot.id); }} />
    </div>
  </div></div>;
}
