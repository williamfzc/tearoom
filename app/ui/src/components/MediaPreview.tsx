/**
 * Bounded Task file previews and image lightbox used by Task Records.
 * The Task transport remains the authority for file access and preview size.
 */
import { useEffect, useState } from "react";
import { transport } from "../ipc/transport";
import type { FilePreview } from "../ipc/types";
import { useResolvedAppearance } from "../state/appearance";
import { RichText } from "./RichText";

const PREVIEWABLE = /\.(png|jpe?g|gif|webp|svg|html?|md|markdown|txt|log|json|mp4|webm)$/i;
export function fileName(file: string | { name?: string; path?: string; file?: string }) { return typeof file === "string" ? file : file.name || file.path || file.file || ""; }
export function isPreviewableFile(name: string) { return PREVIEWABLE.test(name.trim()); }
export function findMentionedFiles(text: string, files: Array<string | { name?: string; path?: string; file?: string }>) { return files.map(fileName).filter((name) => isPreviewableFile(name) && text.includes(name)).slice(0, 4); }

export function MediaPreview({ taskId, file }: { taskId: string; file: string | { name?: string; path?: string; file?: string } }) {
  const name = fileName(file); const [open, setOpen] = useState(false); const [result, setResult] = useState<FilePreview | null>(null); const [error, setError] = useState(""); const appearance = useResolvedAppearance();
  const previewable = isPreviewableFile(name);
  useEffect(() => { if (!open || !previewable) return; let active = true; setResult(null); setError("");
    transport.taskPreview({ task: taskId, file: name }).then((data) => { if (active) setResult(data); }).catch((reason) => { if (active) setError(String(reason?.message || reason)); });
    return () => { active = false; };
  }, [open, previewable, taskId, name]);
  return <div className="preview-item"><button type="button" className="file-chip preview-chip" title={previewable ? `Preview ${name}` : `Open the files folder for ${name}`} aria-expanded={open} onClick={() => { if (!previewable) { transport.taskFilesOpen({ task: taskId }).catch(() => {}); return; } setOpen((value) => !value); }}><span className="mono">{name || "Unnamed file"}</span><span className="preview-chip-hint">{previewable ? (open ? "Hide" : "Preview") : "Open folder"}</span></button>
    {open && <div className="preview-slot">{error ? <p className="error">{error}</p> : !result ? <span className="muted">Loading preview…</span> : <PreviewBody data={result} taskId={taskId} appearance={appearance} />}</div>}</div>;
}

function PreviewBody({ data, taskId, appearance }: { data: FilePreview; taskId: string; appearance: string }) {
  if (data.kind === "image" && data.dataUrl) return <div className="preview-card"><img className="preview-image" src={data.dataUrl} alt={data.file || "Task image"} onClick={() => openLightbox(data.file, data.dataUrl)} /></div>;
  if (data.kind === "video" && data.dataUrl) return <div className="preview-card"><video className="preview-image" src={data.dataUrl} controls preload="metadata" /></div>;
  if (data.kind === "html") return <div className="preview-card"><iframe className="preview-html-frame" sandbox="" srcDoc={themedHtml(data.html, appearance)} title={data.file || "HTML preview"} /></div>;
  if (data.kind === "text" && typeof data.text === "string") return <div className="preview-card">{/\.(md|markdown)$/i.test(data.file || "") ? <RichText className="preview-markdown" text={data.text} /> : <pre className="preview-text">{data.text}</pre>}</div>;
  const reason = "reason" in data ? data.reason : undefined; const size = "size" in data ? data.size : undefined;
  return <div className="preview-card"><p className="helper-text">{reason || `Preview unavailable (${size ?? 0} bytes).`}</p><button type="button" className="secondary" onClick={() => transport.taskFilesOpen({ task: taskId }).catch(() => {})}>Open files folder</button></div>;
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
