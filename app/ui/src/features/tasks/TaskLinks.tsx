// Links tab view for Task Side Peek.
// Displays deduplicated HTTP(S) links with cached backend title/description previews.
import { useEffect, useState } from "react";
import type { BotSummary } from "../../ipc/types";
import type { LinkPreview } from "../../ipc/commands";
import { transport } from "../../ipc/transport";
import type { PreviewTarget } from "../../components/MediaPreview";
import { Icon } from "../../components/Icon";
import {
  formatLinkPath,
  formatLinkSource,
  formatLinkTitle,
  type TaskLinkEntry,
} from "./linkExtract";

const previewCache = new Map<string, LinkPreview>();
const inflight = new Map<string, Promise<LinkPreview>>();
const MAX_CONCURRENT = 3;

function fetchPreviewCached(url: string): Promise<LinkPreview> {
  const cached = previewCache.get(url);
  if (cached) return Promise.resolve(cached);
  const existing = inflight.get(url);
  if (existing) return existing;
  const req = transport.linkPreview({ url })
    .then((res) => {
      previewCache.set(url, res);
      return res;
    })
    .catch((err): LinkPreview => {
      const fallback: LinkPreview = {
        url,
        domain: formatLinkPath(url).split("/")[0] || url,
        ok: false,
        error: err instanceof Error ? err.message : String(err),
      };
      previewCache.set(url, fallback);
      return fallback;
    })
    .finally(() => {
      inflight.delete(url);
    });
  inflight.set(url, req);
  return req;
}

export function TaskLinks({
  taskId,
  links,
  bots,
  onJumpToSeq,
  onOpenFile,
}: {
  taskId: string;
  links: TaskLinkEntry[];
  bots: BotSummary[];
  onJumpToSeq?: (seq: number) => void;
  onOpenFile?: (target: PreviewTarget) => void;
}) {
  const [previews, setPreviews] = useState<Record<string, LinkPreview>>(() => {
    const init: Record<string, LinkPreview> = {};
    for (const entry of links) {
      const cached = previewCache.get(entry.url);
      if (cached) init[entry.url] = cached;
    }
    return init;
  });

  useEffect(() => {
    if (!links.length) return;
    let cancelled = false;
    const missing = links.filter((entry) => !previewCache.has(entry.url));
    const seeded: Record<string, LinkPreview> = {};
    for (const entry of links) {
      const cached = previewCache.get(entry.url);
      if (cached) seeded[entry.url] = cached;
    }
    if (Object.keys(seeded).length) {
      setPreviews((prev) => ({ ...seeded, ...prev }));
    }
    if (!missing.length) return;

    let cursor = 0;
    const runWorker = async () => {
      while (!cancelled && cursor < missing.length) {
        const entry = missing[cursor++]!;
        const res = await fetchPreviewCached(entry.url);
        if (!cancelled) {
          setPreviews((prev) => ({ ...prev, [entry.url]: res }));
        }
      }
    };
    const count = Math.min(MAX_CONCURRENT, missing.length);
    for (let i = 0; i < count; i += 1) void runWorker();
    return () => {
      cancelled = true;
    };
  }, [links]);

  if (!links.length) {
    return <p className="muted links-empty">No links yet.</p>;
  }

  return (
    <div className="links-list" role="list" aria-label="Task links">
      {links.map((entry) => {
        const preview = previews[entry.url] ?? previewCache.get(entry.url);
        const title = formatLinkTitle(entry, preview);
        const siteLabel = preview?.siteName?.trim() || entry.domain;
        const primarySource = entry.sources[0];
        const sourceLabel = primarySource ? formatLinkSource(primarySource, bots) : "";
        const extraSources = entry.sources.length > 1 ? ` +${entry.sources.length - 1}` : "";
        const openPreview = () => {
          onOpenFile?.({
            scope: "link",
            id: taskId,
            file: entry.url,
            url: entry.url,
            title,
            domain: entry.domain,
            siteName: preview?.siteName || undefined,
            description: preview?.description || undefined,
            sourceLabel: sourceLabel ? `${sourceLabel}${extraSources}` : undefined,
            error: preview && !preview.ok ? preview.error : undefined,
          });
        };
        return (
          <article className="link-card" role="listitem" key={entry.url}>
            <div className="link-card-main">
              {onOpenFile ? (
                <button
                  type="button"
                  data-drawer-trigger
                  className="link-card-trigger"
                  onClick={openPreview}
                  aria-label={`Preview ${title}`}
                >
                  <span className="link-card-head">
                    <Icon name="globe" size={13} className="link-card-icon" />
                    <span className="link-card-domain">{siteLabel}</span>
                    {!preview && <Icon name="spinner" size={12} className="spin-icon link-card-spinner" />}
                  </span>
                  <span className="link-card-title">{title}</span>
                  {preview?.description && <span className="link-card-desc">{preview.description}</span>}
                </button>
              ) : (
                <div className="link-card-trigger">
                  <span className="link-card-head">
                    <Icon name="globe" size={13} className="link-card-icon" />
                    <span className="link-card-domain">{siteLabel}</span>
                  </span>
                  <span className="link-card-title">{title}</span>
                  {preview?.description && <span className="link-card-desc">{preview.description}</span>}
                </div>
              )}
              <div className="link-card-meta">
                {primarySource && (
                  primarySource.seq !== null && onJumpToSeq ? (
                    <button
                      type="button"
                      className="link-source-btn"
                      onClick={() => onJumpToSeq(primarySource.seq!)}
                      title={`Jump to ${sourceLabel} in Activity`}
                    >
                      {sourceLabel}{extraSources}
                    </button>
                  ) : (
                    <span className="link-source-label">{sourceLabel}{extraSources}</span>
                  )
                )}
                <a
                  className="link-open-btn"
                  href={entry.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  title={entry.url}
                  onClick={transport.capabilities.runtimeKind === "mcp" ? (event) => { event.preventDefault(); void transport.openExternal(entry.url); } : undefined}
                >
                  Open
                </a>
              </div>
            </div>
          </article>
        );
      })}
    </div>
  );
}
