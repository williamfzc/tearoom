// Pairing gate for browser clients connecting directly to headless `tearoom-server`.
// Handles `#invite=<token>` redemption and manual invite paste/submission.
import { useEffect, useState, type FormEvent } from "react";
import { onUnauthorized, transport } from "../ipc/transport";
import { Icon } from "./Icon";
import { Shell } from "../Shell";

function extractToken(raw: string): string {
  const trimmed = raw.trim();
  const idx = trimmed.indexOf("#invite=");
  if (idx >= 0) return trimmed.slice(idx + "#invite=".length).trim();
  return trimmed;
}

export function RemoteRoot() {
  const [status, setStatus] = useState<"checking" | "paired" | "unpaired">("checking");
  const [host, setHost] = useState(location.origin);
  const [notice, setNotice] = useState("");
  const [input, setInput] = useState("");
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    let active = true;
    const hashToken = extractToken(location.hash.startsWith("#invite=") ? location.hash : "");
    if (hashToken) {
      history.replaceState(null, "", `${location.pathname}${location.search}`);
    }
    const init = async () => {
      try {
        if (hashToken) {
          await transport.redeemInvite(hashToken);
        }
        const info = await transport.getSession();
        if (!active) return;
        if (info.host) setHost(info.host);
        setStatus(info.paired ? "paired" : "unpaired");
      } catch (error) {
        if (!active) return;
        setNotice(error instanceof Error ? error.message : String(error));
        setStatus("unpaired");
      }
    };
    void init();
    const off = onUnauthorized((message) => {
      if (!active) return;
      setNotice(message);
      setStatus("unpaired");
    });
    return () => { active = false; off(); };
  }, []);

  if (status === "paired") return <Shell />;
  if (status === "checking") {
    return (
      <main className="gate">
        <span className="inline-loading"><Icon name="spinner" size={16} className="spin-icon" />Connecting to {host}…</span>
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
      setInput("");
      setStatus("paired");
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <main style={{ display: "grid", placeItems: "center", minHeight: "100vh", padding: 24 }}>
      <form onSubmit={(e) => void submit(e)} style={{
        width: "min(420px, 100%)", padding: 24, borderRadius: 12,
        background: "var(--surface)", border: "1px solid var(--border-strong)",
        display: "grid", gap: 12,
      }}>
        <h1 style={{ margin: 0, fontSize: 18 }}>Pair with Tearoom</h1>
        <p className="muted" style={{ margin: 0, fontSize: 13 }}>
          Host: <span className="mono">{host}</span>
        </p>
        <p className="helper-text" style={{ margin: 0 }}>
          Run <code className="mono">tearoom-server pair</code> on the server and open its link or paste the invite token below.
        </p>
        <input className="text-input mono" type="password" placeholder="Invite link or token"
          value={input} onChange={(e) => setInput(e.target.value)} autoFocus required />
        {notice && <p className="error" role="status" style={{ margin: 0 }}>{notice}</p>}
        <button className="primary" type="submit" disabled={submitting}>
          {submitting ? "Pairing…" : "Connect device"}
        </button>
      </form>
    </main>
  );
}
