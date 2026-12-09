/**
 * Shared React form for creating and editing a Bot in the desktop Outside layer.
 * The modal shell owns focus and lifecycle; this module owns Agent, model, and command state.
 */
import { useState, type FormEvent } from "react";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary } from "../../ipc/types";
import { formatCommandArgv, parseCommandArgv } from "../../presentation";
import { buildBotCommand, EFFORT_LABELS, effortSpecFor, parseBotCommand, templateNameFor } from "./botCommands";

const readinessHints: Record<string, string> = {
  osc7501: "OSC 7501 status reporting supported.",
  plugin: "Supports OSC 7501 via plugin (run `tearoom skill --opencode-plugin` or `--pi-extension`).",
  hc_quiet: "herdr-core template ready (quiet readiness).",
  hc_osc7501: "herdr-core template ready (OSC 7501).",
  quiet_opt_in: "No built-in OSC 7501 detected; enable an hc quiet template for automatic knocks.",
};

export interface BotFormProps {
  mode?: "create" | "edit";
  bot?: BotSummary | null;
  agents: AgentDto[];
  initialSoul?: string;
  submitLabel?: string;
  focusOnMount?: boolean;
  onCancel?: () => void;
  onSubmit: (value: { name: string; command: string[]; soul: string }) => Promise<unknown>;
  onDelete?: () => Promise<void>;
}

const argvText = (raw: string) => { try { return parseCommandArgv(raw); } catch { return []; } };

export function BotForm({ mode = "create", bot = null, agents, initialSoul = "", submitLabel = "Save", focusOnMount = true, onCancel, onSubmit, onDelete }: BotFormProps) {
  const parsed = mode === "edit" && bot ? parseBotCommand(bot.command, agents) : null;
  const preferred = mode === "create"
    ? agents.find((agent) => agent.installed && agent.configured) || agents.find((agent) => agent.installed)
    : agents.find((agent) => agent.id === parsed?.agentId);
  const [selectedId, setSelectedId] = useState(preferred?.id || "");
  const [name, setName] = useState(mode === "edit" ? bot?.name || "" : preferred?.id || "");
  const [nameTouched, setNameTouched] = useState(mode === "edit");
  const [model, setModel] = useState(mode === "edit" ? parsed?.model || "" : preferred?.detectedModel || preferred?.models?.[0] || "");
  const [effort, setEffort] = useState(mode === "edit" ? parsed?.effort || "" : "");
  const [customModel, setCustomModel] = useState("");
  const [command, setCommand] = useState(mode === "edit" ? formatCommandArgv(bot?.command || []) : formatCommandArgv(buildBotCommand(preferred, model)));
  const [soul, setSoul] = useState(mode === "edit" ? initialSoul : "");
  const [quietTemplate, setQuietTemplate] = useState(Boolean(preferred && preferred.readiness === "quiet_opt_in"));
  const [advancedOpen, setAdvancedOpen] = useState(!preferred);
  const [probe, setProbe] = useState("");
  const [probing, setProbing] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const agent = agents.find((item) => item.id === selectedId) || null;
  const effortSpec = effortSpecFor(selectedId || parsed?.argv || []);
  const tier = agent?.readiness || (agent ? "" : "quiet_opt_in");
  const canOptIn = mode === "create" && (!agent || tier === "quiet_opt_in") && !agent?.hasTemplate;
  const nameChange = (value: string) => { setName(value); setNameTouched(true); };
  const selectAgent = (id: string) => {
    const selected = agents.find((item) => item.id === id) || null;
    setSelectedId(id);
    if (selected) {
      if (mode === "create" && (!nameTouched || !name.trim())) setName(selected.templateName || selected.id);
      const selectedModel = selected.detectedModel || selected.models[0] || "";
      setModel(selectedModel);
      setEffort("");
      setCustomModel("");
      setCommand(formatCommandArgv(buildBotCommand(selected, selectedModel, "")));
      setQuietTemplate(selected.readiness === "quiet_opt_in");
    } else {
      setModel(""); setEffort(""); setCustomModel(""); setQuietTemplate(false);
      setAdvancedOpen(true);
    }
    setProbe("");
  };
  const changeModel = (value: string) => {
    setModel(value);
    if (value !== "__custom__") {
      setCustomModel("");
      setCommand(formatCommandArgv(buildBotCommand(agent || undefined, value, effort, argvText(command))));
    }
  };
  const changeEffort = (value: string) => {
    setEffort(value);
    const activeModel = model === "__custom__" ? customModel : (customModel || model);
    setCommand(formatCommandArgv(buildBotCommand(agent || undefined, activeModel, value, argvText(command))));
  };
  async function testReadiness() {
    const argv = argvText(command);
    if (!argv.length) { setProbe("Enter a launch command first."); return; }
    setProbing(true);
    setProbe("Probing via herdr-core…");
    try {
      const result = await transport.agentProbe({ command: argv, timeoutSecs: 4 });
      setProbe(result?.recommendation || (result?.botReady ? "Ready for Bot knocks." : "Not Bot-ready."));
    } catch (reason) { setProbe(String(reason instanceof Error ? reason.message : reason)); }
    finally { setProbing(false); }
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setError(""); setBusy(true);
    try {
      let argv = parseCommandArgv(command);
      if (canOptIn && quietTemplate) {
        const templateName = templateNameFor(agent, argv);
        await transport.hcTemplateSave({ name: templateName, command: formatCommandArgv(argv), description: agent?.name ? `${agent.name} (quiet readiness)` : "Custom CLI (quiet readiness)", readyQuiet: true });
        argv = [templateName];
      }
      const result = await onSubmit({ name: name.trim() || selectedId, command: argv, soul: soul.trim() });
      if (typeof result === "string" && result) setError(result);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  const models = agent ? [...new Set([...(agent.detectedModel ? [agent.detectedModel] : []), ...agent.models])] : [];
  const customChoice = Boolean(agent) && (model === "__custom__" || (Boolean(model) && !models.includes(model)));
  return <form className="bot-editor-form" autoComplete="off" onSubmit={submit}>
    <div className="bot-fields-grid">
      <label className="bot-field"><span className="field-label">Agent</span>
        <select className="text-input" name="bot_agent" value={selectedId} aria-describedby="bot-agent-availability" onChange={(event) => selectAgent(event.target.value)}>
          <AgentOptions agents={agents} /><option value="">Custom command</option>
        </select>
        <span id="bot-agent-availability" className="helper-text" role="status" hidden={!agent || agent.installed}>{agent && !agent.installed ? "Not installed on this computer." : ""}</span>
      </label>
      <label className="bot-field"><span className="field-label">Model</span><span className="model-wrap">
        <select autoFocus={focusOnMount && Boolean(preferred)} className="text-input" name="bot_model" aria-label="Model" disabled={!agent} value={customChoice ? "__custom__" : model} onChange={(event) => changeModel(event.target.value)}>
          {!agent && <option value="">From launch command</option>}
          {models.map((item) => <option key={item} value={item}>{item}{item === agent?.detectedModel ? " (default)" : ""}</option>)}
          {agent && <><option value="">Agent default</option><option value="__custom__">Custom model…</option></>}
        </select>
        {customChoice && <input autoFocus={focusOnMount} className="text-input" name="bot_custom_model" aria-label="Custom model" autoComplete="off" spellCheck={false} placeholder="Enter model ID (e.g. gpt-6.2-sol)" value={customModel || (model !== "__custom__" ? model : "")} onChange={(event) => { setCustomModel(event.target.value); setCommand(formatCommandArgv(buildBotCommand(agent || undefined, event.target.value, effort, argvText(command)))); }} />}
      </span></label>
    </div>
    {effortSpec && (
      <label className="bot-field">
        <span className="field-label">{effortSpec.label}</span>
        <select className="text-input" name="bot_effort" aria-label={effortSpec.label} value={effort} onChange={(event) => changeEffort(event.target.value)}>
          <option value="">Agent default</option>
          {effortSpec.levels.map((level) => <option key={level} value={level}>{EFFORT_LABELS[level] || level}</option>)}
          {effort && !effortSpec.levels.includes(effort) && <option value={effort}>{effort}</option>}
        </select>
      </label>
    )}
    <label className="bot-field"><span className="field-label">Name</span><input autoFocus={focusOnMount && !preferred} className="text-input" name="bot_name" required autoComplete="off" spellCheck={false} placeholder="e.g. builder" aria-describedby="bot-name-hint" value={name} onChange={(event) => nameChange(event.target.value)} /><span id="bot-name-hint" className="helper-text">Used in @mentions. Start with a letter or number, then use letters, numbers, hyphens or underscores.</span></label>
    <label className="bot-field"><span className="field-label">Role &amp; instructions (optional)</span><textarea className="text-area" name="bot_soul" rows={2} placeholder="What should this Bot handle?" value={soul} onChange={(event) => setSoul(event.target.value)} /></label>
    {canOptIn && <label className="bot-quiet-opt"><input type="checkbox" name="bot_hc_quiet_template" checked={quietTemplate} onChange={(event) => setQuietTemplate(event.target.checked)} /><span title={`Saves ~/.config/herdr-core/templates/${templateNameFor(agent, argvText(command))}.md`}>Let Tearoom deliver messages when this Agent is quiet</span></label>}
    <details className="onboarding-advanced" open={advancedOpen} onToggle={(event) => setAdvancedOpen(event.currentTarget.open)}><summary>Advanced</summary>
      <label className="bot-field"><span className="field-label">Launch command</span><textarea className="text-area mono-input" name="launch_command" required rows={2} autoComplete="off" spellCheck={false} placeholder="e.g. pi --model fast" value={command} onChange={(event) => setCommand(event.target.value)} /></label>
      {tier && readinessHints[tier] && <span className="helper-text">{readinessHints[tier]}</span>}
      <div className="bot-probe-row"><button type="button" className="secondary" disabled={busy || probing} onClick={() => void testReadiness()}>Test readiness</button><span className="helper-text" role="status">{probe}</span></div>
    </details>
    {error && <p className={error === "Saved." ? "muted" : "error"} role="alert">{error}</p>}
    <div className="inline-form onboarding-actions"><button type="submit" className="primary" disabled={busy}>{busy ? mode === "create" ? "Creating…" : "Saving…" : submitLabel}</button>
      {onDelete && <DeleteBot bot={bot} onDelete={onDelete} onError={(reason) => setError(String(reason instanceof Error ? reason.message : reason))} />}
      {onCancel && <button type="button" className="secondary" onClick={onCancel}>Cancel</button>}
    </div>
  </form>;
}

function AgentOptions({ agents }: { agents: AgentDto[] }) {
  const template = (agent: AgentDto) => agent.kind === "template" || agent.id.startsWith("template:");
  const groups: [string, AgentDto[]][] = [["Installed", agents.filter((item) => !template(item) && item.installed)], ["herdr-core Templates", agents.filter(template)], ["Not installed", agents.filter((item) => !template(item) && !item.installed)]];
  return <>{groups.filter(([, rows]) => rows.length).map(([title, rows]) => <optgroup key={title} label={title}>{rows.map((item) => <option key={item.id} value={item.id}>{item.name || item.id}</option>)}</optgroup>)}</>;
}

function DeleteBot({ bot, onDelete, onError }: { bot: BotSummary | null; onDelete: () => Promise<void>; onError: (error: unknown) => void }) {
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  async function remove() {
    if (!armed) { setArmed(true); return; }
    setBusy(true);
    try { await onDelete(); } catch (reason) { setArmed(false); onError(reason); }
    finally { setBusy(false); }
  }
  return <button type="button" className="danger-btn" disabled={busy} onClick={() => void remove()}>{armed ? `Confirm delete @${bot?.name || "Bot"}` : "Delete Bot"}</button>;
}
