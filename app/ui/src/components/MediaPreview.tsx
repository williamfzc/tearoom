/**
 * Bounded file previews, third-pane file drawer, and image lightbox.
 * The workspace transport remains the authority for file access and preview size.
 */
import { useEffect, useState } from "react";
import { transport } from "../ipc/transport";
import type { FilePreview } from "../ipc/types";
import { useResolvedAppearance } from "../state/appearance";
import { Icon } from "./Icon";
import { RichText } from "./RichText";

export type PreviewTarget =
  | { scope: "task" | "project"; id: string; file: string; mime?: string; title?: string }
  | { scope: "inline"; id: string; file: string; title: string; markdown: string }
  | {
    scope: "link";
    id: string;
    file: string;
    url: string;
    title: string;
    domain?: string;
    siteName?: string;
    description?: string;
    sourceLabel?: string;
    error?: string;
  };

const PREVIEWABLE = /\.(png|jpe?g|gif|webp|svg|html?|md|markdown|txt|log|json|mp4|webm)$/i;
export function fileName(file: string | { name?: string; path?: string; file?: string }) { return typeof file === "string" ? file : file.name || file.path || file.file || ""; }
export function isPreviewableFile(name: string) { return PREVIEWABLE.test(name.trim()); }
export function findMentionedFiles(text: string, files: Array<string | { name?: string; path?: string; file?: string }>) { return files.map(fileName).filter((name) => isPreviewableFile(name) && text.includes(name)).slice(0, 4); }

function useFilePreview(target: PreviewTarget | null, enabled: boolean) {
  const [result, setResult] = useState<FilePreview | null>(null);
  const [error, setError] = useState("");
  const inlineText = target?.scope === "inline" ? target.markdown : undefined;
  const mime = target && "mime" in target ? target.mime : undefined;
  useEffect(() => {
    if (!enabled || !target) return;
    if (target.scope === "link") {
      setError("");
      setResult(null);
      return;
    }
    if (target.scope === "inline") {
      setError("");
      setResult({ kind: "text", file: target.file, text: target.markdown });
      return;
    }
    let active = true;
    setResult(null);
    setError("");
    const call = target.scope === "project"
      ? transport.projectFilePreview({ project: target.id, file: target.file, mime: target.mime })
      : transport.taskPreview({ task: target.id, file: target.file, mime: target.mime });
    call.then((data) => { if (active) setResult(data); })
      .catch((reason) => { if (active) setError(String(reason?.message || reason)); });
    return () => { active = false; };
  }, [enabled, target?.scope, target?.id, target?.file, mime, inlineText]);
  return { result, error };
}

export function MediaPreview({ taskId, file, activeFile, onOpenFile }: {
  taskId: string;
  file: string | { name?: string; path?: string; file?: string };
  activeFile?: string | null;
  onOpenFile?: (target: PreviewTarget) => void;
}) {
  const name = fileName(file);
  const [open, setOpen] = useState(false);
  const appearance = useResolvedAppearance();
  const previewable = isPreviewableFile(name);
  const isOpen = onOpenFile ? Boolean(activeFile && activeFile === name) : open;
  const canOpen = transport.capabilities.openFiles;
  const { result, error } = useFilePreview({ scope: "task", id: taskId, file: name }, !onOpenFile && open && previewable);
  return <div className="preview-item">
    <button type="button" data-drawer-trigger className="file-chip preview-chip"
      title={previewable ? `Preview ${name}` : canOpen ? `Open the files folder for ${name}` : `${name} cannot be previewed in remote browser`} aria-expanded={isOpen}
      disabled={!previewable && !canOpen}
      onClick={() => {
        if (!previewable) { if (canOpen) transport.taskFilesOpen({ task: taskId }).catch(() => {}); return; }
        if (onOpenFile) onOpenFile({ scope: "task", id: taskId, file: name });
        else setOpen((value) => !value);
      }}>
      <span className="mono">{name || "Unnamed file"}</span>
      <span className="preview-chip-hint">{previewable ? (isOpen ? "Hide" : "Preview") : canOpen ? "Open folder" : "File"}</span>
    </button>
    {!onOpenFile && open && <div className="preview-slot">
      {error ? <p className="error">{error}</p> : !result ? <span className="inline-loading"><Icon name="spinner" size={14} className="spin-icon" />Loading preview…</span>
        : <PreviewBody data={result} taskId={taskId} appearance={appearance} />}
    </div>}
  </div>;
}

export function FilePreviewDrawer({ target, full, onToggleFull, onClose }: {
  target: PreviewTarget | null; full: boolean; onToggleFull(): void; onClose(): void;
}) {
  const appearance = useResolvedAppearance();
  const { result, error } = useFilePreview(target, Boolean(target));
  return <aside id="file-drawer" className={`drawer file-drawer${full ? " fullscreen" : ""}`} hidden={!target} aria-label="File preview">
    <div className="drawer-head" data-tauri-drag-region="deep">
      <button type="button" className="drawer-close" aria-label="Close preview" onClick={onClose}><Icon name="close" size={15} /></button>
      <button type="button" className="icon-button" aria-label={full ? "Exit full screen" : "Full screen"} title={full ? "Exit full screen" : "Full screen"} onClick={onToggleFull}><Icon name={full ? "collapse" : "expand"} size={15} /></button>
      <span className="drawer-name mono">{target?.title || target?.file || "Preview"}</span>
      {target?.scope === "task" && transport.capabilities.openFiles && <button type="button" className="drawer-action"
        onClick={() => transport.taskFilesOpen({ task: target.id }).catch(() => {})}>Open folder</button>}
      {target?.scope === "link" && /^https?:\/\//i.test(target.url) && <a className="drawer-action link-drawer-open"
        href={target.url} target="_blank" rel="noopener noreferrer"
        onClick={transport.capabilities.runtimeKind === "mcp" ? (event) => { event.preventDefault(); void transport.openExternal(target.url); } : undefined}>Open in browser</a>}
    </div>
    <div className="drawer-preview-body">
      {target && (target.scope === "link"
        ? <LinkPreviewBody target={target} />
        : error ? <p className="error">{error}</p> : !result ? <span className="inline-loading"><Icon name="spinner" size={14} className="spin-icon" />Loading preview…</span>
          : <PreviewBody data={result} taskId={target.id} appearance={appearance} />)}
    </div>
  </aside>;
}

function LinkPreviewBody({ target }: { target: Extract<PreviewTarget, { scope: "link" }> }) {
  const safeUrl = /^https?:\/\//i.test(target.url) ? target.url : "";
  return <div className="preview-card link-preview-card">
    <div className="link-preview-meta">
      <Icon name="globe" size={14} className="link-card-icon" />
      <span>{target.siteName || target.domain || target.url}</span>
      {target.sourceLabel && <span className="link-preview-source">· {target.sourceLabel}</span>}
    </div>
    <h2 className="link-preview-title">{target.title}</h2>
    {target.description && <p className="link-preview-desc">{target.description}</p>}
    {target.error && <p className="helper-text">Preview unavailable: {target.error}</p>}
    <p className="link-preview-url mono">{target.url}</p>
    {safeUrl && <div className="link-preview-actions">
      <a className="primary link-preview-cta" href={safeUrl} target="_blank" rel="noopener noreferrer"
        onClick={transport.capabilities.runtimeKind === "mcp" ? (event) => { event.preventDefault(); void transport.openExternal(safeUrl); } : undefined}>Open in browser</a>
    </div>}
  </div>;
}

function PreviewBody({ data, taskId, appearance }: { data: FilePreview; taskId: string; appearance: string }) {
  if (data.kind === "image" && data.dataUrl) return <div className="preview-card"><img className="preview-image" src={data.dataUrl} alt={data.file || "Task image"} onClick={() => openLightbox(data.file, data.dataUrl)} /></div>;
  if (data.kind === "video" && data.dataUrl) return <div className="preview-card"><video className="preview-image" src={data.dataUrl} controls preload="metadata" /></div>;
  if (data.kind === "html") return <div className="preview-card">
    {transport.capabilities.runtimeKind === "mcp" && transport.capabilities.openFiles && (
      <div className="preview-bar"><span className="helper-text">Sandboxed preview — open locally if the host blocks nested frames.</span><button type="button" className="secondary" onClick={() => transport.taskFilesOpen({ task: taskId }).catch(() => {})}>Open files folder</button></div>
    )}
    <iframe className="preview-html-frame" sandbox="" srcDoc={themedHtml(data.html, appearance)} title={data.file || "HTML preview"} />
  </div>;
  if (data.kind === "text" && typeof data.text === "string") return <div className="preview-card">{/\.(md|markdown)$/i.test(data.file || "") ? <RichText className="preview-markdown" text={data.text} /> : <pre className="preview-text">{data.text}</pre>}</div>;
  const reason = "reason" in data ? data.reason : undefined; const size = "size" in data ? data.size : undefined;
  return <div className="preview-card"><p className="helper-text">{reason || `Preview unavailable (${size ?? 0} bytes).`}</p>{transport.capabilities.openFiles && <button type="button" className="secondary" onClick={() => transport.taskFilesOpen({ task: taskId }).catch(() => {})}>Open files folder</button>}</div>;
}

function themedHtml(html: string, appearance: string) {
  const meta = `<meta name="color-scheme" content="${appearance}">`;
  const mark = /<head(?:\s[^>]*)?>/i.exec(html) || /<html(?:\s[^>]*)?>/i.exec(html) || /^\s*<!doctype[^>]*>/i.exec(html);
  const at = mark ? mark.index + mark[0].length : 0;
  return html.slice(0, at) + meta + html.slice(at);
}

export function openLightbox(title: string, dataUrl: string) {
  const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const overlay = document.createElement("div"); overlay.className = "preview-lightbox"; overlay.setAttribute("role", "dialog"); overlay.setAttribute("aria-modal", "true");
  const inner = document.createElement("div"); inner.className = "preview-lightbox-inner"; const head = document.createElement("div"); head.className = "preview-bar";
  const label = document.createElement("span"); label.className = "mono"; label.textContent = title; const close = document.createElement("button"); close.className = "secondary"; close.type = "button"; close.textContent = "Close";
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault(); event.stopImmediatePropagation(); dismiss();
  };
  const dismiss = () => {
    window.removeEventListener("keydown", onKeyDown, true);
    overlay.remove();
    if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
  };
  close.onclick = dismiss; head.append(label, close);
  const image = document.createElement("img"); image.src = dataUrl; image.alt = title || "Preview"; inner.append(head, image); overlay.append(inner);
  overlay.addEventListener("click", (event) => { if (event.target === overlay) dismiss(); });
  window.addEventListener("keydown", onKeyDown, true);
  document.body.append(overlay); close.focus();
}
