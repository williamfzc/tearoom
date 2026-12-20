// Workspace Settings status and recovery actions in the Outside UI layer.
// Reads and operates the existing local service and hc commands.
import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "../../components/Icon";
import { transport } from "../../ipc/transport";
import type { RuntimeStatus } from "../../ipc/types";

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

function StatusCard({ name, label, state, detail, tone }: {
  name: string; label: string; state: string; detail: string; tone: string;
}) {
  const dotTone = tone === "live" ? "is-ready" : tone === "stopped" ? "is-failed" : tone === "waking" ? "is-waking" : "is-off";
  return <div className="runtime-status-card" data-runtime={name} data-state={tone}>
    <span className="runtime-status-line"><span className={`live-dot ${dotTone}`} /><strong>{state}</strong></span>
    <span className="settings-label">{label}</span>
    <span className="runtime-status-detail" title={detail}>{detail}</span>
  </div>;
}

export function RuntimeRecovery({ openRequest, onRecovered }: { openRequest?: number; onRecovered?: () => Promise<void> | void }) {
  const [status, setStatus] = useState<RuntimeStatus>();
  const [failure, setFailure] = useState("");
  const [feedback, setFeedback] = useState("");
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const reading = useRef<Promise<void> | null>(null);
  const refresh = useCallback(() => {
    if (reading.current) return reading.current;
    const request = transport.runtimeStatus().then((value) => {
      setStatus(value);
      setFailure("");
    }).catch((error: unknown) => setFailure(errorText(error))).finally(() => { reading.current = null; });
    reading.current = request;
    return request;
  }, []);

  useEffect(() => {
    if (expanded) void refresh();
  }, [expanded, refresh]);

  const disclosure = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    if (!openRequest) return;
    setExpanded(true);
    disclosure.current?.querySelector("summary")?.focus();
    disclosure.current?.scrollIntoView({ block: "start" });
  }, [openRequest]);

  async function operate<T>(action: () => Promise<T>, success: string | ((result: T) => string)) {
    setBusy(true);
    setFeedback("");
    try {
      const result = await action();
      setArmed(false);
      setFeedback(typeof success === "string" ? success : success(result));
      await refresh();
      await onRecovered?.();
    } catch (error) { setFeedback(errorText(error)); }
    finally { setBusy(false); }
  }

  const running = status?.running ?? status?.service?.running;
  const reachable = status?.hc?.reachable;
  const runtimeError = status?.last_error || status?.workspace?.error || status?.hc?.error || status?.hc?.sessions_error;
  const hasIssue = Boolean(failure || runtimeError || reachable === false);
  const summaryNote = !hasIssue && reachable ? (running ? " (Running)" : " (Idle)") : hasIssue ? " (Needs attention)" : "";
  return <section className="settings-section runtime-recovery" data-runtime-recovery="">
    <header className="settings-section-head">
      <h2 className="settings-section-title">Runtime &amp; recovery</h2>
      <p className="settings-section-desc">Local delivery service and hc terminal runtime.</p>
    </header>
    <details ref={disclosure} className="settings-disclosure runtime-recovery-details" open={expanded} onToggle={(event) => setExpanded(event.currentTarget.open)}>
      <summary><Icon name="chevron" size={13} className="disclosure-chevron" />Inspect runtime status{summaryNote}</summary>
      <div className="settings-subpanel">
        <button type="button" className="secondary" disabled={busy} onClick={() => void refresh()}>Refresh</button>
        <div className="runtime-status-grid">
          <StatusCard name="service" label="Tearoom service"
            state={failure ? "Unavailable" : !status ? "Checking…" : running == null ? "Unknown" : running ? "Running" : "Idle"}
            detail={failure || status?.workspace?.root || status?.service?.workspace?.root || (status ? "Local user service" : "")}
            tone={failure ? "stopped" : !status ? "waking" : running ? "live" : "unknown"} />
          <StatusCard name="hc" label="herdr-core (hc)"
            state={failure ? "Unknown" : !status ? "Checking…" : reachable == null ? "Unknown" : reachable ? "Reachable" : "Unreachable"}
            detail={failure ? "status request failed" : status?.hc?.socket || (status ? "hc socket unavailable" : "")}
            tone={failure ? "unknown" : !status ? "waking" : reachable === false ? "stopped" : reachable ? "live" : "unknown"} />
        </div>
        {status?.hc?.status && <div className="runtime-load">
          <span>Version {status.hc.status.version ?? "Unknown"}</span>
          <span>Uptime {status.hc.status.uptime_ms == null ? "Unknown" : `${Math.floor(status.hc.status.uptime_ms / 60000)} min`}</span>
          <span>{status.hc.status.live ?? 0} live · {status.hc.status.finished ?? 0} finished</span>
          {(status.hc.status.finished ?? 0) > 0 && <button type="button" className="secondary" disabled={busy}
            onClick={() => void operate(async () => {
              const result = await transport.runtimeCleanupFinished();
              if (result.errors.length) {
                await refresh();
                throw new Error(`Cleared ${result.removed}; ${result.errors.join("; ")}`);
              }
              return result.removed;
            }, (count) => `Cleared ${count} finished records in this workspace.`)} title="Clear finished records in this workspace">Clear finished</button>}
        </div>}
        {status?.hc?.sessions && <ul className="runtime-sessions" aria-label="Runtime sessions">
          {status.hc.sessions.filter((session) => session.kind !== "external").map((session) => <li key={session.address}>
            <span className="runtime-session-name"><strong>{session.name}</strong> <span>{session.kind === "service" ? "Service" : session.kind === "bot" ? "Bot" : "Worker"}{session.detail ? ` · ${session.detail}` : ""}</span></span>
            {session.kind === "orphan" && <><span className="runtime-orphan">Orphan worker</span>
              <button type="button" className="secondary" disabled={busy} aria-label={`Kill orphan worker ${session.name}`}
                onClick={() => void operate(() => transport.runtimeCleanupOrphan({ address: session.address }), "Orphan worker terminated.")}>Kill</button></>}
          </li>)}
        </ul>}
        <p className="runtime-status-error" role="alert" hidden={!runtimeError}>{runtimeError}</p>
        {transport.supports("service_restart") && transport.supports("hc_restart") && <div className="runtime-actions">
          <button type="button" className="secondary" data-action="restart-service" disabled={busy}
            onClick={() => void operate(transport.serviceRestart, "Tearoom service restarted.")}>Restart service</button>
          <button type="button" className={`secondary${armed ? " danger" : ""}`} data-action="restart-hc" disabled={busy}
            onClick={() => {
              if (!armed) { setArmed(true); return; }
              void operate(() => transport.hcRestart({ confirm: true }), "hc core restarted. Bot sessions will start again on their next delivery.");
            }}>{armed ? "Confirm restart hc core" : "Restart hc core"}</button>
          {armed && <span className="runtime-hc-confirm">Active terminals will close. Confirm to restart hc.</span>}
        </div>}
        <p className="helper-text settings-feedback" role="status">{feedback}</p>
      </div>
    </details>
  </section>;
}
