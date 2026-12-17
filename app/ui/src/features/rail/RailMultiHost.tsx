/**
 * Unified Needs-you triage and unavailable-host notices rendered inside WorkspaceRail.
 * Keeps single- and multi-host Needs-you rows compact on a single line.
 */
import type { HostKey } from "../../ipc/hosts";
import { hostStatusLabel, type CombinedNeed, type HostDirectoryEntry } from "../../state/hostDirectory";

function compactNeedCue(reasonLabel: string, count?: number): string {
  const base = reasonLabel.includes("Needs your answer")
    ? "Ask"
    : reasonLabel.includes("Blocked")
      ? "Blocked"
      : reasonLabel.includes("attention")
        ? "Attention"
        : reasonLabel;
  return count && count > 1 ? `${base} · ${count}` : base;
}

export function RailNeedsSection({ needs, showHost = true, activeHostKey, activeKind, activeId, activeTaskId, onJump }: {
  needs: CombinedNeed[];
  showHost?: boolean;
  activeHostKey: HostKey;
  activeKind: string;
  activeId: string | null;
  activeTaskId?: string | null;
  onJump: (need: CombinedNeed) => void;
}) {
  if (!needs.length) return null;
  return (
    <section className="rail-group rail-needs-group" aria-label="Needs you">
      <div className="rail-group-head">
        <span className="rail-section rail-section-needs">Needs you</span>
        <span className="rail-count-warn">{needs.length}</span>
      </div>
      <ul id="rail-needs" className="rail-list" role="list">
        {needs.map((need) => {
          const current = activeHostKey === need.hostKey && (
            need.kind === "task"
              ? activeTaskId === need.id
              : activeKind === need.kind && activeId === need.id
          );
          const detail = `${need.reasonLabel}${need.count && need.count > 1 ? ` (${need.count})` : ""}`;
          const cue = showHost ? need.hostLabel : compactNeedCue(need.reasonLabel, need.count);
          return (
            <li key={need.key}>
              <button
                type="button"
                className="rail-item rail-need-item is-needs"
                data-need-key={need.key}
                data-host-key={need.hostKey}
                aria-current={current ? "page" : undefined}
                aria-label={`${need.title}, ${detail}${showHost ? `, ${need.hostLabel}` : ""}`}
                title={`${need.title} · ${detail}${showHost ? ` · ${need.hostLabel}` : ""}`}
                onClick={() => onJump(need)}
              >
                <span className="rail-item-icon" aria-hidden="true"><span className="live-dot is-needs" /></span>
                <span className="rail-item-title rail-need-title">{need.title}</span>
                <span className="rail-need-cue">{cue}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export function RailUnavailableHosts({ unavailable, onOpenSettings }: {
  unavailable: HostDirectoryEntry[];
  onOpenSettings: () => void;
}) {
  if (!unavailable.length) return null;
  return (
    <section className="rail-group rail-unavailable-group" aria-label="Unavailable servers">
      <div className="rail-group-head">
        <span className="rail-section">Unavailable</span>
      </div>
      <ul className="rail-list" role="list">
        {unavailable.map((host) => (
          <li key={host.key}>
            <button
              type="button"
              className="rail-item rail-unavailable-item"
              data-unavailable-host={host.key}
              onClick={onOpenSettings}
            >
              <span className="rail-unavailable-meta">
                <span className="rail-item-title">{host.label}</span>
                <span className="rail-unavailable-status">{hostStatusLabel(host.status)}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
