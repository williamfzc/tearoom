// Workspace Settings owns appearance, Worker access, recovery, and local workspace controls.
// Renders and saves the settings for the active local workspace.
import { useEffect, useRef, useState } from "react";
import type { AgentDto, WorkerPolicy } from "../../ipc/types";
import { transport } from "../../ipc/transport";
import { appearancePreference, setAppearance, type Appearance } from "../../state/appearance";
import { sendModePreference, setSendMode, type SendMode } from "../../state/sendMode";
import { Icon } from "../../components/Icon";
import { RuntimeRecovery } from "./RuntimeRecovery";
import { RemoteAccess } from "./RemoteAccess";

const DEFAULT_POLICY: WorkerPolicy = {
  defaultAgent: "pi",
  allowCustomCommand: false,
  worktreePrompt: false,
  agents: { pi: { allowed: true, model: null } },
};

interface WorkspaceSettingsProps {
  path: string;
  agents?: AgentDto[];
  policy?: WorkerPolicy;
  onSave?: (policy: WorkerPolicy) => Promise<{ policy?: WorkerPolicy } | void>;
  onRecovered?: () => void | Promise<void>;
}

const SETTINGS_SECTIONS = [
  { id: "settings-general", label: "General" },
  { id: "settings-remote", label: "Remote access" },
  { id: "settings-agents", label: "Workers / Agents" },
  { id: "settings-advanced", label: "Advanced" },
] as const;

export function WorkspaceSettings({ path, agents = [], policy = DEFAULT_POLICY, onSave, onRecovered }: WorkspaceSettingsProps) {
  const [appearance, setPreferredAppearance] = useState(appearancePreference());
  const [appearanceFeedback, setAppearanceFeedback] = useState("");
  const [sendMode, setPreferredSendMode] = useState(sendModePreference());
  const [sendModeFeedback, setSendModeFeedback] = useState("");
  const [copyFeedback, setCopyFeedback] = useState("");
  const [activeSection, setActiveSection] = useState<string>(SETTINGS_SECTIONS[0].id);

  async function copyPath(input: HTMLInputElement) {
    try {
      await navigator.clipboard.writeText(path);
      setCopyFeedback("Path copied.");
    } catch {
      input.focus();
      input.select();
      setCopyFeedback("Path selected. Copy it with your keyboard.");
    }
  }

  return (
    <>
      <header className="f6-head" data-tauri-drag-region="deep"><h1 className="room-title" tabIndex={-1}>Settings</h1></header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label="Settings sections">
          {SETTINGS_SECTIONS.map((section) => (
            <button key={section.id} type="button" className="settings-nav-item"
              aria-current={activeSection === section.id ? "location" : undefined}
              onClick={() => {
                setActiveSection(section.id);
                document.getElementById(section.id)?.scrollIntoView({ behavior: "smooth", block: "start" });
              }}>{section.label}</button>
          ))}
        </nav>
        <div className="settings-content">
          <section id="settings-general" className="settings-group">
            <label className="settings-row">
              <span className="settings-label">Appearance</span>
              <select
                className="text-input"
                name="appearance"
                value={appearance}
                onChange={(event) => {
                  const value = event.currentTarget.value as Appearance;
                  setPreferredAppearance(value);
                  setAppearanceFeedback(setAppearance(value) ? "" : "Appearance changed for this session.");
                }}
              >
                <option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option>
              </select>
            </label>
            <p className="helper-text settings-feedback" role="status">{appearanceFeedback}</p>
            <label className="settings-row">
              <span className="settings-label">When a Bot is working</span>
              <select
                className="text-input"
                name="send_mode"
                value={sendMode}
                onChange={(event) => {
                  const value = event.currentTarget.value as SendMode;
                  setPreferredSendMode(value);
                  setSendModeFeedback(setSendMode(value) ? "" : "Send shortcut changed for this session.");
                }}
              >
                <option value="enter_queue">Enter queues · ⌘/Ctrl+Enter follows up</option>
                <option value="enter_followup">Enter follows up · ⌘/Ctrl+Enter queues</option>
              </select>
            </label>
            <p className="helper-text settings-feedback" role="status">{sendModeFeedback || "Shift+Enter adds a newline. When the Bot is idle, either key sends normally."}</p>
            <div className="settings-row settings-workspace" style={{ borderBottom: 0 }}>
              <label className="settings-label" htmlFor="workspace-path">Workspace location</label>
              <div className="settings-path">
                <input className="text-input mono" id="workspace-path" name="workspace_path" value={path} readOnly />
                <button className="secondary" type="button" onClick={(event) => {
                  const input = event.currentTarget.parentElement?.querySelector<HTMLInputElement>("input");
                  if (input) void copyPath(input);
                }}>
                  Copy path
                </button>
              </div>
              <p className="helper-text settings-feedback" role="status">{copyFeedback}</p>
            </div>
          </section>
          <div id="settings-remote">
            {transport.capabilities.localRemoteControl ? <RemoteAccess /> : <RemoteSessionInfo />}
          </div>
          <div id="settings-agents"><WorkerAccess initialAgents={agents} policy={policy || DEFAULT_POLICY} onSave={onSave} /></div>
          <div id="settings-advanced"><RuntimeRecovery onRecovered={onRecovered} /></div>
        </div>
      </div>
    </>
  );
}

function RemoteSessionInfo() {
  const [busy, setBusy] = useState(false);
  return (
    <section className="settings-section">
      <h2 className="settings-heading">Remote session</h2>
      <div className="settings-row">
        <div>
          <p className="settings-label">Connected host</p>
          <p className="helper-text mono">{transport.capabilities.host || location.origin}</p>
        </div>
        <button className="secondary" type="button" disabled={busy} onClick={() => {
          setBusy(true);
          void transport.logout().finally(() => setBusy(false));
        }}>Sign out</button>
      </div>
    </section>
  );
}

interface WorkerAccessProps {
  initialAgents: AgentDto[];
  policy: WorkerPolicy;
  onSave?: WorkspaceSettingsProps["onSave"];
}

function WorkerAccess({ initialAgents, policy, onSave }: WorkerAccessProps) {
  const [draft, setDraft] = useState<WorkerPolicy>(() => structuredClone(policy || DEFAULT_POLICY));
  const [catalog, setCatalog] = useState(initialAgents);
  const [checked, setChecked] = useState<string[]>([]);
  const [scanning, setScanning] = useState(false);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState("");
  const picker = useRef<HTMLDetailsElement>(null);

  useEffect(() => {
    let active = true;
    setScanning(true);
    void transport.agents().then((result) => {
      if (active) setCatalog(result.agents);
    }).catch(() => {}).finally(() => {
      if (active) setScanning(false);
    });
    return () => { active = false; };
  }, []);

  const detected = catalog.filter((agent) => agent.kind !== "template" && (agent.installed || agent.configured));
  const allowed = Object.keys(draft.agents).filter((id) => draft.agents[id]?.allowed);
  const updateRule = (id: string, rule: { allowed: boolean; model: string | null }) =>
    setDraft((current) => ({ ...current, agents: { ...current.agents, [id]: rule } }));

  async function save() {
    setSaving(true);
    setFeedback("");
    try {
      const next: WorkerPolicy = {
        ...draft,
        agents: Object.fromEntries(Object.entries(draft.agents).map(([id, rule]) => [
          id, { ...rule, model: rule.model?.trim() || null },
        ])),
      };
      const result = onSave ? await onSave(next) : await transport.workerPolicyUpdate({ policy: next });
      setDraft(result?.policy ?? next);
      setFeedback("Worker access saved.");
    } catch (error) {
      setFeedback(String(error instanceof Error ? error.message : error));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="settings-worker-policy">
      <h2 className="settings-section-title">Workers / Agents</h2>
      <p className="helper-text">Runtimes Bots and Wakes may use. Interactive Bot choices are unaffected; an empty model keeps the Agent default.</p>
      <div className="settings-worker-toolbar">
        <span className="helper-text">Allowed Agents</span>
        <details className="menu worker-add" ref={picker}>
          <summary aria-label="Add Agents allowed for Workers">+ Add Agent</summary>
          <div className="menu-panel worker-add-panel">
            <p className={`helper-text worker-scan-status${scanning ? " inline-loading is-compact" : ""}`} role="status">
              {scanning && <Icon name="spinner" size={12} className="spin-icon" />}
              {scanning ? "Scanning local Agents…" : "Select detected Agents to allow for Workers."}
            </p>
            {detected.filter((agent) => !draft.agents[agent.id]?.allowed).map((agent) => (
              <label className="worker-agent-option" key={agent.id}>
                <input
                  type="checkbox"
                  name={`worker_add_${agent.id}`}
                  checked={checked.includes(agent.id)}
                  onChange={(event) => {
                    const selected = event.currentTarget.checked;
                    setChecked((ids) => selected
                      ? [...ids, agent.id] : ids.filter((id) => id !== agent.id));
                  }}
                />
                <span>{agent.name || agent.id}</span>
              </label>
            ))}
            {!scanning && detected.every((agent) => draft.agents[agent.id]?.allowed) &&
              <p className="helper-text">Every detected Agent is already allowed.</p>}
            <button
              className="primary worker-add-selected"
              type="button"
              disabled={!checked.length}
              onClick={() => {
                setDraft((current) => ({
                  ...current,
                  agents: Object.fromEntries([
                    ...Object.entries(current.agents),
                    ...checked.map((id) => [id, { allowed: true, model: null }] as const),
                  ]),
                }));
                setChecked([]);
                if (picker.current) picker.current.open = false;
              }}
            >Add selected</button>
          </div>
        </details>
      </div>
      <div className="settings-worker-rows">
        {allowed.length ? allowed.map((id) => {
          const agent = catalog.find((candidate) => candidate.id === id);
          const rule = draft.agents[id]!;
          return (
            <div className="settings-row settings-worker-row" data-agent-id={id} key={id}>
              <span className="settings-worker-identity"><span className="settings-label">{agent?.name || id}</span><code className="settings-worker-id">{id}</code></span>
              <span className="settings-worker-controls">
                <input
                  className="text-input mono"
                  type="text"
                  value={rule.model || ""}
                  placeholder="Default model"
                  name={`worker_model_${id}`}
                  aria-label={`Worker model for ${agent?.name || id}`}
                  onChange={(event) => updateRule(id, { allowed: true, model: event.currentTarget.value || null })}
                />
                <button className="secondary worker-remove" type="button" aria-label={`Remove ${agent?.name || id} from Worker Agents`}
                  onClick={() => updateRule(id, { ...rule, allowed: false })}>Remove</button>
              </span>
            </div>
          );
        }) : <p className="helper-text settings-worker-empty">No Agents are allowed for Workers.</p>}
      </div>
      <label className="settings-custom-command">
        <input type="checkbox" name="worker_allow_custom_command" checked={draft.allowCustomCommand}
          onChange={(event) => {
            const allow = event.currentTarget.checked;
            setDraft((current) => ({ ...current, allowCustomCommand: allow }));
          }} />
        Allow arbitrary custom Worker commands (unsafe; wrappers can bypass Agent rules)
      </label>
      <label className="settings-custom-command">
        <input type="checkbox" name="worker_worktree_prompt" checked={Boolean(draft.worktreePrompt)}
          onChange={(event) => {
            const checked = event.currentTarget.checked;
            setDraft((current) => ({ ...current, worktreePrompt: checked }));
          }} />
        Prompt Bots to isolate Git Tasks in a worktree and bind it as the Task workspace
      </label>
      <button className="primary" type="button" disabled={saving} onClick={() => void save()}>Save Worker access</button>
      <p className="helper-text settings-feedback" role="status">{feedback}</p>
    </section>
  );
}
