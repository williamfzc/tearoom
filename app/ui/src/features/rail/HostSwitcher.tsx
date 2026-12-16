/**
 * Compact deployment switcher rendered at the top of the rail when remote servers are paired.
 * Stays hidden for single-machine users so the rail adds zero extra chrome.
 */
import { useEffect, useState } from "react";
import { setActiveHost, subscribeHostRegistry, useActiveHost, type HostSummary } from "../../ipc/hosts";
import { transport } from "../../ipc/transport";

export function HostSwitcher() {
  const active = useActiveHost();
  const [hosts, setHosts] = useState<HostSummary[]>([]);

  useEffect(() => {
    if (transport.capabilities.isRemote) return;
    let alive = true;
    const load = () => {
      void transport.listHosts().then((list) => { if (alive) setHosts(list); }).catch(() => { if (alive) setHosts([]); });
    };
    load();
    const unsub = subscribeHostRegistry(load);
    return () => { alive = false; unsub(); };
  }, []);

  if (transport.capabilities.isRemote || hosts.length === 0) return null;

  return (
    <div id="host-switcher" className="host-switcher" role="group" aria-label="Workspace host">
      <button
        type="button"
        className={`host-pill${active.kind === "local" ? " is-active" : ""}`}
        aria-pressed={active.kind === "local"}
        onClick={() => setActiveHost({ kind: "local" })}
      >
        Local
      </button>
      {hosts.map((host) => {
        const current = active.kind === "remote" && active.workspaceId === host.workspaceId;
        return (
          <button
            key={host.workspaceId}
            type="button"
            className={`host-pill${current ? " is-active" : ""}`}
            aria-pressed={current}
            title={host.origin}
            onClick={() => setActiveHost({ kind: "remote", workspaceId: host.workspaceId, label: host.label, origin: host.origin })}
          >
            {host.label}
          </button>
        );
      })}
    </div>
  );
}
