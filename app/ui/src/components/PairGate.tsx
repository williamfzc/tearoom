// Pairing gate for browser clients connecting to desktop Remote or `tearoom-server`.
// Handles `#invite=<token>` redemption and manual invite paste/submission.
import { useCallback, useEffect, useState, type FormEvent } from "react";
import { formatDisconnectMessage, HttpTransportError, onDisconnect, onUnauthorized, transport } from "../ipc/transport";
import { Icon } from "./Icon";
import { Shell } from "../Shell";

function extractToken(raw: string): string {
  const trimmed = raw.trim();
  const idx = trimmed.indexOf("#invite=");
  if (idx >= 0) return trimmed.slice(idx + "#invite=".length).trim();
  return trimmed;
}

export function RemoteRoot() {
  const [status, setStatus] = useState<"checking" | "paired" | "unpaired" | "offline">("checking");
  const [terminalAccess, setTerminalAccess] = useState(false);
  const [host, setHost] = useState(location.origin);
  const [notice, setNotice] = useState("");
  const [input, setInput] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const checkSession = useCallback(async (inviteToken?: string) => {
    setStatus("checking");
    setNotice("");
    try {
      if (inviteToken) {
        await transport.redeemInvite(inviteToken);
      }
      const info = await transport.getSession();
      setTerminalAccess(info.capabilities?.terminal === true);
      if (info.host) setHost(info.host);
      setStatus(info.paired ? "paired" : "unpaired");
    } catch (error) {
      if (error instanceof HttpTransportError && (error.kind === "off" || error.kind === "network")) {
        setNotice(formatDisconnectMessage(error));
        setStatus("offline");
        return;
      }
      setNotice(error instanceof Error ? error.message : String(error));
      setStatus("unpaired");
    }
  }, []);

  useEffect(() => {
    let active = true;
    const hashToken = extractToken(location.hash.startsWith("#invite=") ? location.hash : "");
    if (hashToken) {
      history.replaceState(null, "", `${location.pathname}${location.search}`);
    }
    void checkSession(hashToken || undefined);
    const offAuth = onUnauthorized((message) => {
      if (!active) return;
      setNotice(message);
      setStatus("unpaired");
    });
    const offDisconnect = onDisconnect((info) => {
      if (!active) return;
      setNotice(
        info.reason === "off"
          ? "Remote access is off on the desktop. Turn it on in Settings → Remote access, then retry."
          : "Connection lost to the desktop app. Check your network and retry.",
      );
    });
    return () => { active = false; offAuth(); offDisconnect(); };
  }, [checkSession]);

  if (status === "paired") return <Shell terminalAccess={terminalAccess} />;
  if (status === "checking") {
    return (
      <main className="gate">
        <span className="inline-loading"><Icon name="spinner" size={16} className="spin-icon" />Connecting to {host}…</span>
      </main>
    );
  }
  if (status === "offline") {
    return (
      <main className="gate">
        <div className="modal-form gate-card">
          <h2>Disconnected</h2>
          <p className="muted">Host: <span className="mono">{host}</span></p>
          <p className="error" role="alert">{notice || "Cannot reach the desktop app."}</p>
          <div className="inline-form modal-actions">
            <button className="primary" type="button" onClick={() => void checkSession()}>Retry connection</button>
          </div>
        </div>
      </main>
    );
  }

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const token = extractToken(input);
    if (!token) return;
    setSubmitting(true);
    setNotice("");
    try {
      await transport.redeemInvite(token);
      const info = await transport.getSession();
      if (!info.paired) throw new Error("Pairing could not be verified.");
      setTerminalAccess(info.capabilities?.terminal === true);
      setInput("");
      setStatus("paired");
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <main className="gate">
      <form className="modal-form gate-card" onSubmit={(e) => void submit(e)}>
        <h2>Pair with Tearoom</h2>
        <p className="muted">
          Host: <span className="mono">{host}</span>
        </p>
        <p className="helper-text">
          Scan the QR code or open the pairing link from Remote access in the desktop app.
          On a headless server, run <code className="mono">tearoom server pair</code>. You can also paste the link or token below.
        </p>
        <input className="text-input mono" type="password" name="invite_token" aria-label="Invite link or token"
          placeholder="Invite link or token" value={input} onChange={(e) => setInput(e.target.value)} autoFocus required />
        {notice && <p className="error" role="status">{notice}</p>}
        <div className="inline-form modal-actions">
          <button className="primary" type="submit" disabled={submitting}>
            {submitting ? "Pairing…" : "Connect device"}
          </button>
        </div>
      </form>
    </main>
  );
}
