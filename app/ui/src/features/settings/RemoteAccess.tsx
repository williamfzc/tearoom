// Remote access owns the desktop-side one-click QR/URL phone pairing controls.
// Pairs on the local network or through a supplied HTTPS address.
import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "../../components/Icon";
import type { CommandResult } from "../../ipc/commands";
import { invoke } from "../../ipc/transport";
type RemoteStatus = CommandResult["remote_status"];
interface RemoteInvite { url: string; qr: string; expiresAt: number }
function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
function isLoopback(hostname: string): boolean {
  const host = hostname.toLowerCase();
  return host === "localhost" || host === "127.0.0.1";
}
function normalizeOrigin(value: string): { origin?: string; error?: string } {
  const input = value.trim();
  if (!input) return { error: "Enter the trusted HTTPS base URL first." };
  try {
    const url = new URL(input);
    const loopbackHttp = url.protocol === "http:" && isLoopback(url.hostname) && url.port === "7761";
    if (url.protocol !== "https:" && !loopbackHttp) {
      return { error: "Use HTTPS. HTTP is accepted only for localhost:7761 or 127.0.0.1:7761 development." };
    }
    if (url.username || url.password || url.search || url.hash || url.pathname !== "/") {
      return { error: "Use a base URL without credentials, a path, query parameters, or a fragment." };
    }
    return { origin: url.origin };
  } catch {
    return { error: "Enter a valid HTTPS base URL." };
  }
}
function remainingSeconds(expiresAt: number, now = Date.now()): number {
  return Math.max(0, Math.ceil((expiresAt - now) / 1000));
}
function deviceDate(epochSeconds: number): string {
  return new Date(epochSeconds * 1000).toLocaleDateString();
}
export function RemoteAccess() {
  const [origin, setOrigin] = useState("");
  const [invite, setInvite] = useState<RemoteInvite | null>(null);
  const [remaining, setRemaining] = useState(0);
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [feedback, setFeedback] = useState("");
  const [error, setError] = useState("");
  const [originError, setOriginError] = useState("");
  const [available, setAvailable] = useState(true);
  const [busy, setBusy] = useState(false);
  const [stopping, setStopping] = useState(false);
  const mounted = useRef(true);
  const pending = useRef(false);
  const devicesBeforeInvite = useRef(0);
  const startGeneration = useRef(0);
  const originTouched = useRef(false);
  const refreshStatus = useCallback(async (): Promise<RemoteStatus | null> => {
    const generation = startGeneration.current;
    try {
      const next = await invoke("remote_status");
      if (!mounted.current || generation !== startGeneration.current) return next;
      setAvailable(true);
      setStatus(next);
      if (!originTouched.current && next.origin?.startsWith("https://")) setOrigin(next.origin);
      if (pending.current && !next.invitePending) {
        pending.current = false;
        setInvite(null);
        setRemaining(0);
        setFeedback(next.deviceCount > devicesBeforeInvite.current ? "Device paired." : "Pairing invitation ended.");
      }
      return next;
    } catch (err) {
      if (!mounted.current) return null;
      setAvailable(false);
      if (!errorMessage(err).includes("unavailable")) setError("Remote access is not available right now.");
      return null;
    }
  }, []);
  useEffect(() => {
    mounted.current = true;
    void refreshStatus();
    return () => {
      mounted.current = false;
      startGeneration.current += 1;
      if (pending.current) {
        pending.current = false;
        void invoke("remote_cancel").catch(() => {});
      }
    };
  }, [refreshStatus]);
  useEffect(() => {
    if (!invite) return;
    const tick = () => {
      const next = remainingSeconds(invite.expiresAt);
      setRemaining(next);
      if (next === 0) {
        pending.current = false;
        setInvite(null);
        setBusy(true);
        void invoke("remote_cancel").then(refreshStatus).catch((err) => {
          if (mounted.current) setError(errorMessage(err));
        }).finally(() => { if (mounted.current) setBusy(false); });
      }
    };
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [invite, refreshStatus]);
  useEffect(() => {
    if (!invite && !status?.active) return;
    const timer = window.setInterval(() => { void refreshStatus(); }, 1500);
    return () => window.clearInterval(timer);
  }, [available, invite, refreshStatus, status?.active]);
  async function start(customOrigin?: string) {
    let targetOrigin: string | undefined;
    if (customOrigin !== undefined) {
      const parsed = normalizeOrigin(customOrigin);
      setOriginError(parsed.error || "");
      if (!parsed.origin) return;
      targetOrigin = parsed.origin;
    } else {
      setOriginError("");
    }
    setFeedback("");
    setError("");
    const generation = ++startGeneration.current;
    setBusy(true);
    try {
      const result = await invoke("remote_start", targetOrigin ? { origin: targetOrigin } : {});
      if (!mounted.current || generation !== startGeneration.current) {
        await invoke("remote_cancel").catch(() => {});
        return;
      }
      if (!result?.url || !result?.qr || !Number.isFinite(result.expiresIn)) {
        throw new Error("Remote pairing returned an incomplete invitation.");
      }
      // Ignore status requests made before this invitation was created.
      startGeneration.current += 1;
      pending.current = true;
      devicesBeforeInvite.current = status?.deviceCount ?? 0;
      setAvailable(true);
      setError("");
      setInvite({ url: result.url, qr: result.qr, expiresAt: Date.now() + Math.max(1, result.expiresIn) * 1000 });
      setRemaining(Math.max(1, Math.ceil(result.expiresIn)));
      setStatus((current) => ({
        origin: new URL(result.url).origin,
        connected: current?.connected ?? false,
        active: true,
        deviceCount: current?.deviceCount ?? 0,
        invitePending: true,
        devices: current?.devices ?? [],
      }));
      void refreshStatus();
    } catch (err) {
      pending.current = false;
      if (mounted.current) {
        const message = errorMessage(err);
        if (message.includes("unavailable")) {
          setError("Remote pairing is available in the desktop app.");
        } else {
          setError(message || "Could not start remote pairing.");
        }
      }
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  async function cancel() {
    startGeneration.current += 1;
    setBusy(true);
    setError("");
    setFeedback("");
    try {
      await invoke("remote_cancel");
      if (!mounted.current) return;
      pending.current = false;
      setInvite(null);
      setRemaining(0);
      const next = await refreshStatus();
      if (mounted.current) setFeedback(
        next && next.deviceCount > devicesBeforeInvite.current ? "Device paired." : "Pairing invitation canceled.",
      );
    } catch (err) {
      if (mounted.current) setError(errorMessage(err) || "Could not cancel the pairing invitation.");
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  async function stop(deviceId?: string) {
    startGeneration.current += 1;
    setStopping(true);
    setFeedback("");
    setError("");
    try {
      if (deviceId) await invoke("remote_revoke", { deviceId });
      else await invoke("remote_stop");
      if (!mounted.current) return;
      startGeneration.current += 1;
      if (deviceId) {
        await refreshStatus();
        if (mounted.current) setFeedback("Device disconnected.");
        return;
      }
      pending.current = false;
      setInvite(null);
      setRemaining(0);
      setStatus({ origin: null, connected: false, active: false, deviceCount: 0, invitePending: false, devices: [] });
      setFeedback("Remote access disconnected.");
    } catch (err) {
      if (mounted.current) setError(errorMessage(err) || "Could not disconnect remote access.");
    } finally {
      if (mounted.current) setStopping(false);
    }
  }
  async function copyInvite() {
    if (!invite) return;
    try {
      await navigator.clipboard.writeText(invite.url);
      if (mounted.current) setFeedback("Pairing link copied.");
    } catch {
      if (mounted.current) setFeedback("Copy is unavailable here; scan the QR code instead.");
    }
  }
  const connected = Boolean(status?.connected);
  const activeInvite = invite && remaining > 0 ? invite : null;
  return (
    <section className="settings-section" aria-labelledby="remote-access-title">
      <header className="settings-section-head">
        <h2 className="settings-section-title" id="remote-access-title">Remote access</h2>
      </header>
      {!available && <p className="helper-text" role="status">Remote pairing is available in the desktop app.</p>}
      <div className="settings-row is-last">
        <div className="settings-row-info">
          <span className="settings-label">{status?.active ? "Remote access on" : "Phone pairing"}</span>
          <span className="settings-desc">{status?.active
            ? `${status.origin || "Remote access is active."} · ${connected ? `${status.deviceCount} paired ${status.deviceCount === 1 ? "device" : "devices"}` : "No paired devices"}`
            : "Pair over local Wi-Fi. Devices stay paired for up to 30 days across app restarts."}</span>
        </div>
        <div className="settings-row-control">
          {activeInvite ? <button className="secondary" type="button" disabled={busy || stopping} onClick={() => void cancel()}>Cancel</button>
            : <button className={status?.active ? "secondary" : "primary"} type="button" disabled={busy || stopping || !available || !status}
              onClick={() => void start()}>{busy ? "Generating…" : status?.active ? "Add device" : "Connect phone"}</button>}
          {status?.active && <button className="secondary danger" type="button" disabled={stopping || busy} onClick={() => void stop()}>{stopping ? "Disconnecting…" : "Disconnect all"}</button>}
        </div>
      </div>
      {Boolean(status?.devices?.length) && (
        <details className="settings-disclosure">
          <summary><Icon name="chevron" size={13} className="disclosure-chevron" />Paired devices</summary>
          {status?.devices.map((device) => (
            <div className="settings-row" key={device.id}>
              <div className="settings-row-info">
                <span className="settings-label">{device.label}</span>
                <span className="settings-desc mono">{device.id}</span>
                <span className="settings-desc">Paired {deviceDate(device.pairedAt)} · Expires {deviceDate(device.expiresAt)}</span>
              </div>
              <div className="settings-row-control">
                <button className="secondary danger" type="button" disabled={busy || stopping}
                  aria-label={`Disconnect ${device.label} (${device.id})`} onClick={() => void stop(device.id)}>Disconnect</button>
              </div>
            </div>
          ))}
        </details>
      )}
      {error && <p className="runtime-status-error" role="alert">{error}</p>}
      {activeInvite && (
        <div className="settings-subpanel">
          <span className="settings-label">Scan QR code or open link</span>
          <img src={activeInvite.qr} alt="QR code for remote device pairing" width={220} height={220} className="remote-qr-img" />
          <code className="helper-text remote-invite-url">{activeInvite.url}</code>
          <div className="runtime-actions">
            <button className="secondary" type="button" onClick={() => void copyInvite()}>Copy link</button>
            <span className="helper-text">Invitation expires in {remaining}s.</span>
          </div>
        </div>
      )}
      {!status?.active && !activeInvite && (
        <details className="settings-disclosure">
          <summary><Icon name="chevron" size={13} className="disclosure-chevron" />Use a custom HTTPS address</summary>
          <div className="settings-subpanel">
            <p className="helper-text">Point your HTTPS reverse proxy to <code>http://127.0.0.1:7761</code>.</p>
            <label className="settings-workspace">
              <span className="settings-label">Trusted base URL</span>
              <input className="text-input mono" type="url" inputMode="url" autoComplete="url" spellCheck={false}
                placeholder="https://remote.example.com" value={origin} onChange={(event) => { originTouched.current = true; setOrigin(event.currentTarget.value); setOriginError(""); }} />
            </label>
            {originError && <p className="helper-text settings-feedback" role="status">{originError}</p>}
            <div className="runtime-actions">
              <button className="secondary" type="button" disabled={busy || !available || !status} onClick={() => void start(origin)}>Generate custom link</button>
            </div>
          </div>
        </details>
      )}
      <p className="helper-text settings-feedback" role="status">{feedback}</p>
    </section>
  );
}
