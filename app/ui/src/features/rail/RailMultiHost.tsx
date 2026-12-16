/**
 * Multi-host navigation sections rendered inside WorkspaceRail when remote servers are paired.
 * Owns the combined Needs-you jump list and always-visible unavailable-home text notices.
 */
import type { HostKey } from "../../ipc/hosts";
import { hostStatusLabel, type CombinedNeed, type HostDirectoryEntry } from "../../state/hostDirectory";

export function RailNeedsSection({ needs, activeHostKey, activeKind, activeId, activeTaskId, onJump }: {
  needs: CombinedNeed[];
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
      <div id="rail-needs" className="rail-list">
        {needs.map((need) => {
          const current = activeHostKey === need.hostKey && (
            need.kind === "task"
              ? activeTaskId === need.id
              : activeKind === need.kind && activeId === need.id
          );
          return (
            <button
              key={need.key}
              type="button"
              className="rail-item rail-need-item is-needs"
              data-need-key={need.key}
              data-host-key={need.hostKey}
              aria-current={current ? "page" : undefined}
              onClick={() => onJump(need)}
            >
              <span className="live-dot is-needs" aria-hidden="true" />
              <span className="rail-need-meta">
                <span className="rail-need-head">
                  <span className="rail-item-title">{need.title}</span>
                  <span className="rail-host-tag">{need.hostLabel}</span>
                </span>
                <span className="rail-need-reason">
                  {need.reasonLabel}{need.count && need.count > 1 ? ` (${need.count})` : ""}
                </span>
              </span>
            </button>
          );
        })}
      </div>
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
      <div className="rail-list">
        {unavailable.map((host) => (
          <button
            key={host.key}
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
        ))}
      </div>
    </section>
  );
}
