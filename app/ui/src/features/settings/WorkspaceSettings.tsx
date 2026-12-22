// Workspace Settings owns appearance, Worker access, recovery, and local workspace controls.
// Renders and saves the settings for the active local workspace.
import { useEffect, useRef, useState } from "react";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import type { AgentDto, WorkerPolicy } from "../../ipc/types";
import { transport } from "../../ipc/transport";
import { sendModePreference, setSendMode, type SendMode } from "../../state/sendMode";
import { Icon } from "../../components/Icon";
import { Select } from "../../components/Select";
import { RuntimeRecovery } from "./RuntimeRecovery";
import { RemoteAccess } from "./RemoteAccess";
import { RemoteServers } from "./RemoteServers";
import { ThemeSettings } from "./ThemeSettings";
const DEFAULT_POLICY: WorkerPolicy = {
  defaultAgent: "pi", priority: ["pi"], allowCustomCommand: false,
  worktreePrompt: false, agents: { pi: { allowed: true, model: null } },
};
interface WorkspaceSettingsProps {
  path: string;
  hostLabel?: string;
  agents?: AgentDto[];
  policy?: WorkerPolicy;
  recoveryRequest?: number;
  onSave?: (policy: WorkerPolicy) => Promise<{ policy?: WorkerPolicy } | void>;
  onRecovered?: () => void | Promise<void>;
}
const SETTINGS_SECTIONS = [
  { id: "settings-general", label: "General", icon: "settings" },
  { id: "settings-remote", label: "Remote access", icon: "phone" },
  { id: "settings-agents", label: "Workers / Agents", icon: "cpu" },
  { id: "settings-advanced", label: "Advanced", icon: "pulse" },
] as const;
export function WorkspaceSettings({ path, hostLabel, agents = [], policy = DEFAULT_POLICY, recoveryRequest, onSave, onRecovered }: WorkspaceSettingsProps) {
  const [sendMode, setPreferredSendMode] = useState(sendModePreference());
  const [sendModeFeedback, setSendModeFeedback] = useState("");
  const [copyFeedback, setCopyFeedback] = useState("");
  const canEditPolicy = transport.supports("worker_policy_update");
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
      <header className="f6-head" data-tauri-drag-region="deep"><div className="f6-head-left"><h1 className="room-title" tabIndex={-1}>Settings</h1>{hostLabel && <span className="host-context-label">{hostLabel}</span>}</div></header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label="Settings sections">
          {SETTINGS_SECTIONS.filter((section) => (section.id !== "settings-agents" || canEditPolicy) && (section.id !== "settings-remote" || transport.capabilities.canManageHosts || transport.capabilities.canLogout)).map((section) => (
            <button key={section.id} type="button" className="settings-nav-item"
              aria-current={activeSection === section.id ? "location" : undefined}
              onClick={() => {
                setActiveSection(section.id);
                document.getElementById(section.id)?.scrollIntoView({ behavior: "smooth", block: "start" });
              }}>
              <Icon name={section.icon} size={14} className="settings-nav-icon" />
              <span>{section.label}</span>
            </button>
          ))}
        </nav>
        <div className="settings-content">
          <section id="settings-general" className="settings-section">
            <header className="settings-section-head">
              <h2 className="settings-section-title">General</h2>
            </header>
            {transport.capabilities.runtimeKind === "mcp" ? <div className="settings-row"><div className="settings-row-info"><p className="settings-label">Appearance</p><p className="settings-desc">Follows your host app theme.</p></div></div> : <ThemeSettings />}
            <div className="settings-row">
              <div className="settings-row-info">
                <label className="settings-label" htmlFor="settings-send-mode">When a Bot is working</label>
                <p className="settings-desc" role="status">
                  {sendModeFeedback || "Shift+Enter inserts a newline."}
                </p>
              </div>
              <div className="settings-row-control">
                <Select
                  id="settings-send-mode"
                  className="text-input"
                  name="send_mode"
                  aria-label="When a Bot is working"
                  value={sendMode}
                  options={[
                    { value: "enter_queue", label: "Enter queues · ⌘↵ follows up" },
                    { value: "enter_followup", label: "Enter follows up · ⌘↵ queues" },
                  ]}
                  onChange={(value) => {
                    const next = value as SendMode;
                    setPreferredSendMode(next);
                    setSendModeFeedback(setSendMode(next) ? "" : "Send shortcut changed for this session.");
                  }}
                />
              </div>
            </div>
            <div className="settings-row is-last">
              <div className="settings-row-info">
                <label className="settings-label" htmlFor="workspace-path">Workspace location</label>
                {copyFeedback && <p className="settings-desc" role="status">{copyFeedback}</p>}
              </div>
              <div className="settings-row-control settings-path">
                <input className="text-input mono" id="workspace-path" name="workspace_path" value={path} readOnly />
                <button className="secondary" type="button" onClick={(event) => {
                  const input = event.currentTarget.parentElement?.querySelector<HTMLInputElement>("input");
                  if (input) void copyPath(input);
                }}>
                  Copy path
                </button>
              </div>
            </div>
          </section>
          {(transport.capabilities.canManageHosts || transport.capabilities.canLogout) && <div id="settings-remote">
            {transport.capabilities.canLogout ? <RemoteSessionInfo /> : <>{transport.capabilities.localRemoteControl && <RemoteAccess />}<RemoteServers /></>}
          </div>}
          {canEditPolicy && <div id="settings-agents"><WorkerAccess initialAgents={agents} policy={policy || DEFAULT_POLICY} onSave={onSave} /></div>}
          <div id="settings-advanced" onFocus={() => setActiveSection("settings-advanced")}><RuntimeRecovery openRequest={recoveryRequest} onRecovered={onRecovered} /></div>
        </div>
      </div>
    </>
  );
}
function RemoteSessionInfo() {
  const [busy, setBusy] = useState(false);
  return (
    <section className="settings-section">
      <header className="settings-section-head">
        <h2 className="settings-section-title">Remote session</h2>
      </header>
      <div className="settings-row is-last">
        <div className="settings-row-info">
          <p className="settings-label">Connected host</p>
          <p className="settings-desc mono">{transport.capabilities.host || location.origin}</p>
        </div>
        <div className="settings-row-control">
          <button className="secondary" type="button" disabled={busy} onClick={() => {
            setBusy(true);
            void transport.logout().finally(() => setBusy(false));
          }}>Sign out</button>
        </div>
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
  const [saved, setSaved] = useState<WorkerPolicy>(() => structuredClone(policy || DEFAULT_POLICY));
  const [catalog, setCatalog] = useState(initialAgents);
  const [scanning, setScanning] = useState(false);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState("");
  const [pickerOpen, setPickerOpen] = useState(false);
  const drag = useRef<{ id: string; pointer: number } | null>(null);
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
  const addable = detected.filter((agent) => !draft.agents[agent.id]?.allowed);
  const priority = [...(draft.priority || []), ...Object.keys(draft.agents).filter((id) => !draft.priority?.includes(id))];
  const allowed = priority.filter((id) => draft.agents[id]?.allowed);
  async function persist(nextDraft: WorkerPolicy, rollback = false, message = "Worker access saved.") {
    setDraft(nextDraft);
    setSaving(true);
    setFeedback("");
    try {
      const next: WorkerPolicy = {
        ...nextDraft,
        agents: Object.fromEntries(Object.entries(nextDraft.agents).map(([id, rule]) => [
          id, { ...rule, model: rule.model?.trim() || null },
        ])),
      };
      const result = onSave ? await onSave(next) : await transport.workerPolicyUpdate({ policy: next });
      const committed = result?.policy ?? next;
      setDraft(committed);
      setSaved(committed);
      setFeedback(message);
    } catch (error) {
      if (rollback) setDraft(saved);
      setFeedback(String(error instanceof Error ? error.message : error));
    } finally {
      setSaving(false);
    }
  }
  function reorder(id: string, target: number, focusDirection?: "up" | "down") {
    if (saving) return;
    const from = allowed.indexOf(id);
    if (from < 0 || target < 0 || target >= allowed.length || from === target) return;
    const reordered = [...allowed];
    reordered.splice(target, 0, ...reordered.splice(from, 1));
    let index = 0;
    const nextPriority = priority.map((item) => draft.agents[item]?.allowed ? reordered[index++]! : item);
    void persist({ ...draft, priority: nextPriority }, true, `${id} moved to position ${target + 1} of ${allowed.length}.`);
    if (focusDirection) requestAnimationFrame(() => {
      const direction = (focusDirection === "up" && target === 0) ? "down" : (focusDirection === "down" && target === allowed.length - 1) ? "up" : focusDirection;
      document.querySelector<HTMLButtonElement>(`[data-agent-id="${CSS.escape(id)}"] [data-move="${direction}"]`)?.focus();
    });
  }
  const updateModel = (id: string, value: string) =>
    setDraft((current) => ({ ...current, agents: { ...current.agents, [id]: { allowed: true, model: value || null } } }));
  return (
    <section className="settings-section settings-worker-policy">
      <header className="settings-section-head">
        <h2 className="settings-section-title">Workers / Agents</h2>
        <p className="settings-section-desc">Agents that Bots and Wakes may spawn. Leave model empty for default.</p>
      </header>
      <div className="settings-worker-toolbar">
        <span><span className="settings-worker-toolbar-label">Allowed Agents</span><span className="settings-desc"> · Top agent is preferred</span></span>
        <DropdownMenu.Root modal={false} open={pickerOpen} onOpenChange={setPickerOpen}>
          <DropdownMenu.Trigger asChild>
            <button type="button" className="secondary worker-add-trigger" disabled={saving || (!scanning && !addable.length)}
              aria-label="Add Agents allowed for Workers">+ Add Agent</button>
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content className="menu-panel floating-menu worker-add-panel" align="end" sideOffset={6}
              onCloseAutoFocus={(event) => event.preventDefault()}>
              {scanning && (
                <p className="helper-text worker-scan-status inline-loading is-compact" role="status">
                  <Icon name="spinner" size={12} className="spin-icon" />Scanning local Agents…
                </p>
              )}
              {addable.map((agent) => (
                <DropdownMenu.Item className="menu-item" key={agent.id} onSelect={() => {
                  setPickerOpen(false);
                  void persist({ ...draft, priority: priority.includes(agent.id) ? priority : [...priority, agent.id], agents: { ...draft.agents, [agent.id]: { allowed: true, model: draft.agents[agent.id]?.model || null } } });
                }}>
                  {agent.name || agent.id}
                </DropdownMenu.Item>
              ))}
              {!scanning && !addable.length && <p className="helper-text worker-scan-status">All detected Agents are allowed.</p>}
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
      </div>
      <div className="settings-worker-rows">
        {allowed.length ? allowed.map((id, index) => {
          const agent = catalog.find((candidate) => candidate.id === id);
          const rule = draft.agents[id]!;
          return (
            <div className="settings-row settings-worker-row" data-agent-id={id} key={id}>
              <span className="settings-worker-order">
                <span className="worker-drag" aria-hidden="true" title="Drag to reorder" onPointerDown={(event) => {
                  if (saving || event.button !== 0) return;
                  drag.current = { id, pointer: event.pointerId };
                  event.currentTarget.setPointerCapture(event.pointerId);
                }} onPointerUp={(event) => {
                  if (drag.current?.pointer !== event.pointerId) return;
                  const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-agent-id]");
                  drag.current = null;
                  if (row?.dataset.agentId) reorder(id, allowed.indexOf(row.dataset.agentId));
                }} onPointerCancel={() => { drag.current = null; }}><Icon name="grip" size={14} /></span>
                <span className="settings-worker-move">
                  <button type="button" data-move="up" aria-label={`Move ${agent?.name || id} up`} disabled={index === 0} aria-disabled={saving} onClick={() => reorder(id, index - 1, "up")}><Icon name="arrow-up" size={14} /></button>
                  <button type="button" data-move="down" aria-label={`Move ${agent?.name || id} down`} disabled={index === allowed.length - 1} aria-disabled={saving} onClick={() => reorder(id, index + 1, "down")}><Icon name="arrow-down" size={14} /></button>
                </span>
              </span>
              <span className="settings-row-info settings-worker-identity"><span className="settings-label">{agent?.name || id}</span><code className="settings-worker-id">{id}</code></span>
              <span className="settings-row-control settings-worker-controls">
                <input className="text-input mono" type="text" disabled={saving} value={rule.model || ""} placeholder="Default model"
                  name={`worker_model_${id}`} aria-label={`Worker model for ${agent?.name || id}`}
                  onChange={(event) => updateModel(id, event.currentTarget.value)}
                  onKeyDown={(event) => { if (event.key === "Enter") event.currentTarget.blur(); }}
                  onBlur={() => {
                    if ((rule.model?.trim() || null) !== (saved.agents[id]?.model?.trim() || null)) void persist(draft);
                  }} />
                <button className="secondary worker-remove" type="button" disabled={saving} aria-label={`Remove ${agent?.name || id} from Worker Agents`}
                  onClick={() => void persist({ ...draft, agents: { ...draft.agents, [id]: { ...rule, allowed: false } } })}>Remove</button>
              </span>
            </div>
          );
        }) : <p className="helper-text settings-worker-empty">No Agents are allowed for Workers.</p>}
      </div>
      <div className="settings-checks">
        <label className="settings-custom-command">
          <input type="checkbox" name="worker_allow_custom_command" disabled={saving} checked={draft.allowCustomCommand}
            onChange={(e) => { void persist({ ...draft, allowCustomCommand: e.currentTarget.checked }); }} />
          <span>Allow custom Worker commands (unsafe)</span>
        </label>
        <label className="settings-custom-command">
          <input type="checkbox" name="worker_worktree_prompt" disabled={saving} checked={Boolean(draft.worktreePrompt)}
            onChange={(e) => { void persist({ ...draft, worktreePrompt: e.currentTarget.checked }); }} />
          <span>Isolate Git Tasks in a worktree as the Task workspace</span>
        </label>
      </div>
      {feedback && <p className="settings-feedback" role="status">{feedback}</p>}
    </section>
  );
}
