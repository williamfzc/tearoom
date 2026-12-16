/**
 * Shared React form for creating and editing a Bot in the desktop Outside layer.
 * The modal shell owns focus and lifecycle; this module owns Agent and command state.
 */
import { useState, type FormEvent } from "react";
import { Select, type SelectGroup, type SelectOption } from "../../components/Select";
import { activeHostKey, LOCAL_HOST_KEY, type HostKey } from "../../ipc/hosts";
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSummary } from "../../ipc/types";
import { formatCommandArgv, parseCommandArgv } from "../../presentation";
import { parseBotCommand, templateNameFor } from "./botCommands";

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
  hostKey?: HostKey;
  agents: AgentDto[];
  initialSoul?: string;
  submitLabel?: string;
  focusOnMount?: boolean;
  onCancel?: () => void;
  onSubmit: (value: { name: string; command: string[]; soul: string }) => Promise<unknown>;
  onDelete?: () => Promise<void>;
}

const argvText = (raw: string) => { try { return parseCommandArgv(raw); } catch { return []; } };

export function BotForm({ mode = "create", bot = null, hostKey, agents, initialSoul = "", submitLabel = "Save", focusOnMount = true, onCancel, onSubmit, onDelete }: BotFormProps) {
  const targetHost = hostKey ?? activeHostKey();
  const parsed = mode === "edit" && bot ? parseBotCommand(bot.command, agents) : null;
  const preferred = mode === "create"
    ? agents.find((agent) => agent.installed && agent.configured) || agents.find((agent) => agent.installed)
    : agents.find((agent) => agent.id === parsed?.agentId);
  const [selectedId, setSelectedId] = useState(preferred?.id || "");
  const [name, setName] = useState(mode === "edit" ? bot?.name || "" : preferred?.id || "");
  const [nameTouched, setNameTouched] = useState(mode === "edit");
  const [command, setCommand] = useState(mode === "edit" ? formatCommandArgv(bot?.command || []) : formatCommandArgv(preferred?.command || []));
  const [soul, setSoul] = useState(mode === "edit" ? initialSoul : "");
  const [quietTemplate, setQuietTemplate] = useState(Boolean(preferred && preferred.readiness === "quiet_opt_in"));
  const [probe, setProbe] = useState("");
  const [probeOutput, setProbeOutput] = useState("");
  const [probing, setProbing] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const agent = agents.find((item) => item.id === selectedId) || null;
  const tier = agent?.readiness || (agent ? "" : "quiet_opt_in");
  const presetReady = Boolean(agent?.installed && agent.configured && tier !== "quiet_opt_in");
  const canOptIn = mode === "create" && (!agent || tier === "quiet_opt_in") && !agent?.hasTemplate;
  const nameChange = (value: string) => { setName(value); setNameTouched(true); };
  const selectAgent = (id: string) => {
    const selected = agents.find((item) => item.id === id) || null;
    setSelectedId(id);
    if (selected) {
      if (mode === "create" && (!nameTouched || !name.trim())) setName(selected.templateName || selected.id);
      setCommand(formatCommandArgv(selected.command || []));
      setQuietTemplate(selected.readiness === "quiet_opt_in");
    } else {
      setQuietTemplate(false);
    }
    setProbe("");
    setProbeOutput("");
  };
  async function testReadiness() {
    const argv = argvText(command);
    if (!argv.length) { setProbe("Enter a launch command first."); setProbeOutput(""); return; }
    setProbing(true);
    setProbe("Probing via herdr-core…");
    setProbeOutput("");
    try {
      const result = await transport.forHost(targetHost).agentProbe({ command: argv, timeoutSecs: 6, ...(bot?.home ? { cwd: bot.home } : {}) });
      setProbe(result?.recommendation || (result?.botReady ? "Ready for Bot knocks." : "Not Bot-ready."));
      setProbeOutput(!result?.botReady && result?.output ? result.output : "");
    } catch (reason) { setProbe(String(reason instanceof Error ? reason.message : reason)); setProbeOutput(""); }
    finally { setProbing(false); }
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setError(""); setBusy(true);
    try {
      let argv = parseCommandArgv(command);
      if (canOptIn && quietTemplate) {
        const templateName = templateNameFor(agent, argv);
        await transport.forHost(targetHost).hcTemplateSave({ name: templateName, command: formatCommandArgv(argv), description: agent?.name ? `${agent.name} (quiet readiness)` : "Custom CLI (quiet readiness)", readyQuiet: true });
        argv = [templateName];
      }
      const result = await onSubmit({ name: name.trim() || selectedId, command: argv, soul: soul.trim() });
      if (typeof result === "string" && result) setError(result);
    } catch (reason) { setError(String(reason instanceof Error ? reason.message : reason)); }
    finally { setBusy(false); }
  }
  return <form className="bot-editor-form" autoComplete="off" onSubmit={submit}>
    <div className="bot-fields-grid">
      <div className="bot-field"><label className="field-label" htmlFor="bot-agent-select">Agent</label>
        <Select id="bot-agent-select" className="text-input" name="bot_agent" aria-label="Agent" value={selectedId} aria-describedby="bot-agent-availability" options={agentSelectOptions(agents)} onChange={selectAgent} />
        <span id="bot-agent-availability" className="helper-text" role="status" hidden={!agent || agent.installed}>{agent && !agent.installed ? (targetHost === LOCAL_HOST_KEY ? "Not installed on this computer." : "Not installed on this server.") : ""}</span>
      </div>
      <label className="bot-field"><span className="field-label">Name</span>
        <input autoFocus={focusOnMount && Boolean(preferred)} className="text-input" name="bot_name" required autoComplete="off" spellCheck={false} placeholder="e.g. builder" aria-describedby="bot-name-hint" value={name} onChange={(event) => nameChange(event.target.value)} />
        <span id="bot-name-hint" className="helper-text">Used in @mentions.</span>
      </label>
    </div>
    <label className="bot-field"><span className="field-label">Launch command</span>
      <textarea autoFocus={focusOnMount && !preferred} className="text-area mono-input" name="launch_command" required rows={2} autoComplete="off" spellCheck={false} placeholder="e.g. pi --model fast" aria-describedby="bot-command-hint" value={command} onChange={(event) => setCommand(event.target.value)} />
      <span id="bot-command-hint" className="helper-text">Pass <code>--model</code>, <code>--effort</code>, or any CLI flags.</span>
    </label>
    {!presetReady && (
      <>
        {tier && readinessHints[tier] && <p className="helper-text">{readinessHints[tier]}</p>}
        <div className="bot-probe-row"><button type="button" className="secondary" disabled={busy || probing} onClick={() => void testReadiness()}>Test readiness</button><span className="helper-text" role="status">{probe}</span></div>
        {probeOutput && <pre className="bot-probe-output">{probeOutput}</pre>}
      </>
    )}
    <label className="bot-field"><span className="field-label">Role &amp; instructions (optional)</span><textarea className="text-area" name="bot_soul" rows={2} placeholder="What should this Bot handle?" value={soul} onChange={(event) => setSoul(event.target.value)} /></label>
    {canOptIn && <label className="bot-quiet-opt"><input type="checkbox" name="bot_hc_quiet_template" checked={quietTemplate} onChange={(event) => setQuietTemplate(event.target.checked)} /><span title={`Saves ~/.config/herdr-core/templates/${templateNameFor(agent, argvText(command))}.md`}>Let Tearoom deliver messages when this Agent is quiet</span></label>}
    {error && <p className={error === "Saved." ? "muted" : "error"} role="alert">{error}</p>}
    <div className="inline-form modal-actions onboarding-actions">
      {onDelete && <DeleteBot bot={bot} onDelete={onDelete} onError={(reason) => setError(String(reason instanceof Error ? reason.message : reason))} />}
      {onCancel && <button type="button" className="secondary" onClick={onCancel}>Cancel</button>}
      <button type="submit" className="primary" disabled={busy}>{busy ? mode === "create" ? "Creating…" : "Saving…" : submitLabel}</button>
    </div>
  </form>;
}

function agentSelectOptions(agents: AgentDto[]): Array<SelectOption | SelectGroup> {
  const template = (agent: AgentDto) => agent.kind === "template" || agent.id.startsWith("template:");
  const groups: [string, AgentDto[]][] = [
    ["Installed", agents.filter((item) => !template(item) && item.installed)],
    ["herdr-core Templates", agents.filter(template)],
    ["Not installed", agents.filter((item) => !template(item) && !item.installed)],
  ];
  return [
    ...groups.filter(([, rows]) => rows.length).map(([label, rows]) => ({
      label,
      options: rows.map((item) => ({ value: item.id, label: item.name || item.id })),
    })),
    { value: "", label: "Custom command" },
  ];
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
  return <button type="button" className="danger-btn modal-actions-start" disabled={busy} onClick={() => void remove()}>{armed ? `Confirm delete @${bot?.name || "Bot"}` : "Delete Bot"}</button>;
}
