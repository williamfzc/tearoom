/**
 * Desktop settings panel for pairing, checking, and removing remote Tearoom servers.
 * Keeps bearer tokens in Rust (`remote-hosts.json`) and enforces workspace_id continuity.
 */
import { useCallback, useEffect, useState } from "react";
import { subscribeHostRegistry, type HostHealth, type HostSummary } from "../../ipc/hosts";
import { transport } from "../../ipc/transport";

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function statusLabel(health?: HostHealth): string {
  if (!health) return "Checking…";
  if (health.status === "online") return "Online";
  if (health.status === "mismatch") return "Workspace mismatch";
  if (health.status === "revoked") return "Revoked";
  return "Offline";
}

function displayOrigin(origin: string): string {
  return origin.replace(/^http:\/\//, "");
}

export function RemoteServers() {
  const [hosts, setHosts] = useState<HostSummary[]>([]);
  const [health, setHealth] = useState<Record<string, HostHealth>>({});
  const [invite, setInvite] = useState("");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState("");

  const refresh = useCallback(async () => {
    try {
      const list = await transport.listHosts();
      setHosts(list);
      const checks = await Promise.all(
        list.map(async (h) => {
          try { return [h.workspaceId, await transport.checkHost(h.workspaceId)] as const; }
          catch (err) { return [h.workspaceId, { workspaceId: h.workspaceId, status: "offline", error: errorText(err) } as HostHealth] as const; }
        }),
      );
      setHealth(Object.fromEntries(checks));
    } catch {
      setHosts([]);
    }
  }, []);

  useEffect(() => {
    void refresh();
    return subscribeHostRegistry(() => { void refresh(); });
  }, [refresh]);

  async function onPair(event: React.FormEvent) {
    event.preventDefault();
    if (!invite.trim()) { setError("Paste the invite URL from `tearoom server pair`."); return; }
    setBusy(true); setError(""); setFeedback("");
    try {
      const paired = await transport.pairHost(invite.trim(), label.trim() || undefined);
      setInvite(""); setLabel("");
      setFeedback(`Paired ${paired.label}.`);
      await refresh();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function onRemove(host: HostSummary) {
    setError(""); setFeedback("");
    try {
      await transport.removeHost(host.workspaceId);
      setFeedback(`Removed ${host.label}.`);
      await refresh();
    } catch (err) {
      setError(errorText(err));
    }
  }

  return (
    <section className="settings-section" aria-label="Paired servers">
      <header className="settings-section-head">
        <h2 className="settings-section-title">Paired servers</h2>
        <p className="settings-section-desc">
          Connect always-on <code>tearoom server</code> deployments on your LAN or VPN. Their Bots and Projects appear directly in the left rail.
        </p>
      </header>
      {hosts.map((host) => {
        const info = health[host.workspaceId];
        const statusTone = info?.status === "mismatch" || info?.status === "revoked"
          ? "is-warn"
          : info?.status === "offline"
            ? "is-offline"
            : "";
        return (
          <div key={host.workspaceId} className="settings-row">
            <div className="settings-row-info">
              <p className="settings-label">{host.label}</p>
              <p className="settings-desc remote-host-meta">
                <span className="remote-host-origin">{displayOrigin(host.origin)}</span>
                <span aria-hidden="true">·</span>
                <span className={`remote-host-status ${statusTone}`.trim()}>{statusLabel(info)}</span>
              </p>
              {info?.error && <p className="field-error">{info.error}</p>}
            </div>
            <div className="settings-row-control remote-host-actions">
              <button type="button" className="remote-host-remove" onClick={() => void onRemove(host)}>Remove</button>
            </div>
          </div>
        );
      })}
      <form className="settings-row is-last remote-pair-form" onSubmit={(e) => void onPair(e)}>
        <div className="settings-row-info">
          <label className="settings-label" htmlFor="remote-server-invite">Pair a server</label>
          <p className="settings-desc">Run <code>tearoom server pair</code> on your server and paste the invite URL.</p>
          {error && <p className="field-error" role="alert">{error}</p>}
          {feedback && <p className="settings-feedback" role="status">{feedback}</p>}
        </div>
        <div className="settings-row-control remote-pair-controls">
          <input id="remote-server-label" className="text-input" placeholder="Label (e.g. Devbox)" value={label} onChange={(e) => setLabel(e.target.value)} />
          <input id="remote-server-invite" className="text-input" placeholder="Invite URL (#invite=…)" value={invite} onChange={(e) => setInvite(e.target.value)} />
          <div className="remote-pair-actions">
            <button type="submit" className="primary" disabled={busy}>{busy ? "Pairing…" : "Connect"}</button>
          </div>
        </div>
      </form>
    </section>
  );
}
