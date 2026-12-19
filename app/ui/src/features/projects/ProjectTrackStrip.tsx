// Per-label track pulse strip for the Project Board.
// Surfaces active, attention-needed, and stale tag tracks as direct 1-click filters when 2+ open tracks exist.
import { Icon } from "../../components/Icon";
import { LiveTime } from "../../components/LiveTime";
import { summarizeTaskLabels, type TaskPulseInput } from "../../state/taskProgress";

export function ProjectTrackStrip({ tasks, activeTag, onSelectTag }: {
  tasks: TaskPulseInput[];
  activeTag: string;
  onSelectTag: (tag: string) => void;
}) {
  const tracks = summarizeTaskLabels(tasks);
  if (tracks.length < 2 && activeTag === "all") return null;
  if (tracks.length === 0) return null;
  return (
    <div className="project-track-strip" role="group" aria-label="Task tracks">
      {tracks.map((track) => {
        const active = activeTag === track.tag;
        const summary = track.needs > 0
          ? `${track.needs} need your attention`
          : track.working > 0
            ? `${track.working} advancing`
            : `${track.open} open`;
        return (
          <button
            key={track.tag}
            type="button"
            className={`track-pill${active ? " is-active" : ""}${track.tone === "needs" ? " is-needs" : ""}`}
            aria-pressed={active}
            data-track-tag={track.tag}
            title={`#${track.tag} · ${summary}${active ? " (click to clear filter)" : ""}`}
            onClick={() => onSelectTag(track.tag)}
          >
            {track.tone === "needs"
              ? <span className="live-dot is-needs" aria-hidden="true" />
              : track.tone === "working"
                ? <Icon name="spinner" size={11} className="spin-icon track-pill-spinner" />
                : null}
            <span className="track-pill-label">#{track.tag}</span>
            {track.tone === "needs" && <span className="track-pill-meta is-needs">{track.needs}</span>}
            {track.tone === "idle" && track.latestAt && <LiveTime at={track.latestAt} compact className="track-pill-meta" />}
          </button>
        );
      })}
    </div>
  );
}
