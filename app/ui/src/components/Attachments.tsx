/**
 * Attachment controls for shared Record composers and timeline Records.
 * Upload state stays local to the composer; Records retain only file refs.
 */
import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import type { AttachmentRef } from "../ipc/types";
import type { Editor } from "@tiptap/core";
import { transport } from "../ipc/transport";
import { Icon } from "./Icon";
import { openLightbox, type PreviewTarget } from "./MediaPreview";

interface Item { id: number; file?: File; status: "uploading" | "ready" | "error"; error?: string; ref?: AttachmentRef; previewUrl?: string }
export interface AttachmentHandle { refs(): AttachmentRef[]; clearSent(refs: AttachmentRef[]): void; restoreRefs(refs: AttachmentRef[]): void; trigger(): void }
export interface AttachmentState { total: number; ready: number; waiting: number }
interface Props { scope: "project" | "task"; id: string; name: string; editor: Editor | null; onChange(state: AttachmentState): void }
const MAX_FILE = 16 * 1024 * 1024;
const IMAGE_EXTENSIONS: Record<string, string> = {
  "image/png": "png", "image/jpeg": "jpg", "image/jpg": "jpg", "image/gif": "gif",
  "image/webp": "webp", "image/svg+xml": "svg", "image/bmp": "bmp", "image/tiff": "tiff",
};

const PREVIEW_CACHE_MAX = 64;
const previewCache = new Map<string, string>();
function previewKey(scope: "project" | "task", id: string, file: string) { return `${scope}:${id}:${file}`; }
export function cacheAttachmentPreview(scope: "project" | "task", id: string, file: string, dataUrl: string) {
  const key = previewKey(scope, id, file);
  previewCache.delete(key);
  previewCache.set(key, dataUrl);
  while (previewCache.size > PREVIEW_CACHE_MAX) {
    const oldest = previewCache.keys().next().value;
    if (oldest === undefined) break;
    previewCache.delete(oldest);
  }
}
export function isInlineImageAttachment(ref: Pick<AttachmentRef, "mime">): boolean {
  const mime = (ref.mime || "").toLowerCase();
  return mime.startsWith("image/") && mime !== "image/svg+xml";
}

function textOnlyNamesFiles(plain: string, files: File[]): boolean {
  const lines = plain.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
  return lines.length > 0 && lines.every((line) => files.some((file) => {
    const name = file.name.trim();
    return Boolean(name) && (line === name || line.endsWith(`/${name}`) || line.endsWith(`\\${name}`));
  }));
}

function isImageOnlyHtml(html: string): boolean {
  if (!html || !/<img\b/i.test(html) || /<(?:table|ul|ol|li|pre|blockquote|h[1-6])\b/i.test(html)) return false;
  const text = html.replace(/<style[\s\S]*?<\/style>/gi, "").replace(/<[^>]*>/g, "").replace(/&nbsp;/gi, " ").trim();
  return !text || /^https?:\/\/\S+$/i.test(text);
}

export function extractPastedFiles(data: DataTransfer | null): File[] {
  if (!data) return [];
  const fromItems = Array.from(data.items || [])
    .filter((item) => item.kind === "file")
    .map((item) => item.getAsFile())
    .filter((file): file is File => Boolean(file));
  const files = fromItems.length ? fromItems : Array.from(data.files || []);
  if (!files.length) return [];
  const plain = (data.getData("text/plain") || "").trim();
  if (!plain || textOnlyNamesFiles(plain, files)) return files;
  const html = (data.getData("text/html") || "").trim();
  const allImages = files.every((file) => file.type.startsWith("image/"));
  if (allImages && /^https?:\/\/\S+$/i.test(plain) && isImageOnlyHtml(html)) return files;
  return [];
}

function normalizePastedFile(file: File, existingNames: Set<string>): File {
  const mime = (file.type || "").toLowerCase();
  const inferredExt = IMAGE_EXTENSIONS[mime];
  let name = file.name.trim();
  if (!name) name = inferredExt ? `pasted-image.${inferredExt}` : "pasted-file";
  else if (inferredExt && !/\.[a-z0-9]{1,12}$/i.test(name)) name = `${name}.${inferredExt}`;
  if (existingNames.has(name)) {
    const dot = name.lastIndexOf(".");
    const stem = dot > 0 ? name.slice(0, dot) : name;
    const ext = dot > 0 ? name.slice(dot) : "";
    let n = 2;
    while (existingNames.has(`${stem}-${n}${ext}`)) n += 1;
    name = `${stem}-${n}${ext}`;
  }
  existingNames.add(name);
  return name === file.name ? file : new File([file], name, { type: file.type, lastModified: file.lastModified });
}

export const Attachments = forwardRef<AttachmentHandle, Props>(function Attachments({ scope, id, name, editor, onChange }, ref) {
  const [items, setItems] = useState<Item[]>([]);
  const [feedback, setFeedback] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const nextId = useRef(1);
  const itemsRef = useRef(items);
  itemsRef.current = items;

  useImperativeHandle(ref, () => ({
    refs: () => items.flatMap((item) => item.ref ? [item.ref] : []),
    clearSent: (refs) => setItems((current) => current.filter((item) => !item.ref || !refs.includes(item.ref))),
    restoreRefs: (refs) => setItems(refs.map((attachment) => ({ id: nextId.current++, status: "ready" as const, ref: attachment }))),
    trigger: () => input.current?.click(),
  }), [items]);

  const upload = async (file: File, retry?: Item) => {
    if (!file.size) { setFeedback("Attachment is empty"); return; }
    if (file.size > MAX_FILE) { setFeedback("Attachment exceeds 16 MiB"); return; }
    const item: Item = retry ?? { id: nextId.current++, file, status: "uploading" };
    setItems((current) => retry ? current.map((entry) => entry.id === retry.id ? { ...entry, status: "uploading", error: undefined } : entry) : [...current, item]);
    setFeedback("");
    try {
      const bytes = new Uint8Array(await file.arrayBuffer()); let binary = "";
      for (let offset = 0; offset < bytes.length; offset += 0x8000) binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
      const mime = file.type || "application/octet-stream";
      const encoded = btoa(binary);
      const previewUrl = mime.startsWith("image/") && mime !== "image/svg+xml" ? `data:${mime};base64,${encoded}` : undefined;
      if (previewUrl) setItems((current) => current.map((entry) => entry.id === item.id ? { ...entry, previewUrl } : entry));
      const args = { name: file.name, mime, data: encoded };
      const uploaded = scope === "project" ? await transport.projectAttachmentUpload({ project: id, ...args }) : await transport.taskAttachmentUpload({ task: id, ...args });
      const attachment = uploaded as AttachmentRef;
      if (previewUrl && attachment.file) cacheAttachmentPreview(scope, id, attachment.file, previewUrl);
      const duplicate = itemsRef.current.some((entry) => entry.id !== item.id && entry.status === "ready" && entry.ref?.file === attachment.file);
      if (duplicate) {
        setFeedback("Already attached.");
        setItems((current) => current.filter((entry) => entry.id !== item.id));
        return;
      }
      setItems((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: "ready", ref: attachment, previewUrl } : entry));
    } catch (error) { setItems((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: "error", error: String((error as Error).message || error) } : entry)); }
  };

  const add = (files: File[], normalize = false) => {
    const existing = new Set(itemsRef.current.map((item) => item.ref?.name || item.file?.name || ""));
    const list = normalize ? files.map((file) => normalizePastedFile(file, existing)) : files;
    if (itemsRef.current.length + list.length > 8 || [...itemsRef.current.map((item) => item.ref?.size ?? item.file?.size ?? 0), ...list.map((file) => file.size)].reduce((sum, size) => sum + size, 0) > 64 * 1024 * 1024) {
      setFeedback("Attach up to 8 files and 64 MiB per message.");
      return;
    }
    list.forEach((file) => void upload(file));
  };

  const ready = items.filter((item) => item.status === "ready").length;
  useLayoutEffect(() => onChange({ total: items.length, ready, waiting: items.length - ready }), [items.length, ready, onChange]);
  return <>
    {items.length > 0 && <div className="attachment-list">{items.map((item, index) => {
      const label = item.ref?.name || item.file?.name || "Attachment";
      return item.previewUrl ? (
        <div className={`attachment-chip attachment-thumb is-${item.status}`} key={item.id} title={item.error || label}>
          <button type="button" className="attachment-thumb-btn" aria-label={`Preview ${label}`} onClick={() => openLightbox(label, item.previewUrl!)}>
            <img className="attachment-thumb-img" src={item.previewUrl} alt={label} />
          </button>
          {item.status === "uploading" && <span className="attachment-thumb-badge" aria-label="Uploading"><Icon name="spinner" size={11} className="spin-icon" /></span>}
          {item.status === "error" && item.file && <button type="button" className="secondary attachment-thumb-retry" onClick={() => void upload(item.file!, item)}>Retry</button>}
          <button type="button" className="icon-button attachment-thumb-remove" aria-label={`Remove ${label}`} onClick={() => setItems((current) => current.filter((_, i) => i !== index))}><Icon name="close" size={11} /></button>
        </div>
      ) : (
        <div className={`attachment-chip is-${item.status}`} key={item.id}>
          <span className="attachment-name">{label}</span>{item.status === "uploading" && <span className="inline-loading is-compact"><Icon name="spinner" size={11} className="spin-icon" />Uploading…</span>}{item.error && <span className="error">{item.error}</span>}
          {item.status === "error" && item.file && <button type="button" className="secondary" onClick={() => void upload(item.file!, item)}>Retry</button>}
          <button type="button" className="icon-button" aria-label={`Remove ${label}`} onClick={() => setItems((current) => current.filter((_, i) => i !== index))}><Icon name="close" size={13} /></button>
        </div>
      );
    })}</div>}
    {feedback && <span className="error" role="status">{feedback}</span>}
    <input ref={input} id={`${name}-files`} type="file" multiple hidden onChange={(event) => { add(Array.from(event.currentTarget.files || [])); event.currentTarget.value = ""; }} />
    {editor && <AttachmentEvents editor={editor} onFiles={(files, fromPaste) => add(files, fromPaste)} />}
  </>;
});

function AttachmentEvents({ editor, onFiles }: { editor: Editor; onFiles(files: File[], fromPaste?: boolean): void }) {
  const onFilesRef = useRef(onFiles);
  onFilesRef.current = onFiles;
  useEffect(() => {
    const dom = editor.view.dom;
    const paste = (event: Event) => {
      const e = event as ClipboardEvent;
      const files = extractPastedFiles(e.clipboardData);
      if (files.length) { e.preventDefault(); e.stopImmediatePropagation(); onFilesRef.current(files, true); }
    };
    const dragover = (event: Event) => event.preventDefault();
    const drop = (event: Event) => {
      const e = event as DragEvent;
      if (e.dataTransfer?.files.length) { e.preventDefault(); e.stopImmediatePropagation(); onFilesRef.current(Array.from(e.dataTransfer.files), false); }
    };
    dom.addEventListener("paste", paste, true); dom.addEventListener("dragover", dragover, true); dom.addEventListener("drop", drop, true);
    return () => { dom.removeEventListener("paste", paste, true); dom.removeEventListener("dragover", dragover, true); dom.removeEventListener("drop", drop, true); };
  }, [editor]);
  return null;
}

function downloadBlob(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob); const anchor = document.createElement("a");
  anchor.href = url; anchor.download = name; anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 0);
}

function dataUrlBlob(dataUrl: string, mime: string) {
  const binary = atob(String(dataUrl).split(",")[1] || "");
  return new Blob([Uint8Array.from(binary, (char) => char.charCodeAt(0))], { type: mime || "application/octet-stream" });
}

function fetchAttachmentPreview(scope: "project" | "task", id: string, ref: AttachmentRef) {
  return scope === "project"
    ? transport.projectFilePreview({ project: id, file: ref.file, mime: ref.mime })
    : transport.taskPreview({ task: id, file: ref.file, mime: ref.mime });
}

function AttachmentImageThumb({ scope, id, refItem }: { scope: "project" | "task"; id: string; refItem: AttachmentRef }) {
  const key = previewKey(scope, id, refItem.file);
  const [url, setUrl] = useState<string | null>(() => previewCache.get(key) ?? null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const cached = previewCache.get(key);
    if (cached) { setUrl(cached); setFailed(false); return; }
    let active = true;
    fetchAttachmentPreview(scope, id, refItem).then((result: any) => {
      if (!active) return;
      if (result?.dataUrl) { cacheAttachmentPreview(scope, id, refItem.file, result.dataUrl); setUrl(result.dataUrl); }
      else setFailed(true);
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [key, scope, id, refItem.file, refItem.mime]);
  if (failed) {
    return <button type="button" data-drawer-trigger className="file-chip attachment-link" onClick={async (event) => {
      const button = event.currentTarget; button.disabled = true;
      try {
        const result: any = await fetchAttachmentPreview(scope, id, refItem);
        if (result?.dataUrl) { cacheAttachmentPreview(scope, id, refItem.file, result.dataUrl); setUrl(result.dataUrl); setFailed(false); openLightbox(refItem.name, result.dataUrl); }
        else throw new Error(result?.reason || "Preview unavailable");
      } catch (error) { button.title = String((error as Error).message || error); } finally { button.disabled = false; }
    }}>{refItem.name}</button>;
  }
  if (!url) return <span className="attachment-inline-thumb is-loading" role="status" aria-label={`Loading ${refItem.name}`}><Icon name="spinner" size={13} className="spin-icon" /></span>;
  return <button type="button" data-drawer-trigger className="attachment-inline-thumb" aria-label={`Preview ${refItem.name}`} title={refItem.name} onClick={() => openLightbox(refItem.name, url)}>
    <img className="attachment-inline-thumb-img" src={url} alt={refItem.name} loading="lazy" decoding="async" />
  </button>;
}

export function AttachmentLinks({ scope, id, refs, onOpenFile }: { scope: "project" | "task"; id: string; refs: AttachmentRef[]; onOpenFile?: (target: PreviewTarget) => void }) {
  if (!refs.length) return null;
  return <div className="attachment-links">{refs.map((ref) => isInlineImageAttachment(ref)
    ? <AttachmentImageThumb key={`${ref.name}:${ref.file}`} scope={scope} id={id} refItem={ref} />
    : <button type="button" data-drawer-trigger className="file-chip attachment-link" key={`${ref.name}:${ref.file}`} onClick={async (event) => {
      const button = event.currentTarget; button.disabled = true;
      try {
        const result: any = await fetchAttachmentPreview(scope, id, ref);
        if (result.kind === "download" && result.dataUrl) downloadBlob(dataUrlBlob(result.dataUrl, result.mime || ref.mime), ref.name);
        else if (result.dataUrl) openLightbox(ref.name, result.dataUrl);
        else if ((result.text || result.html) && onOpenFile) onOpenFile({ scope, id, file: ref.file, mime: ref.mime, title: ref.name });
        else if (result.text || result.html) downloadBlob(new Blob([result.text || result.html], { type: ref.mime || "text/plain" }), ref.name);
        else throw new Error(result.reason || "Preview unavailable");
      } catch (error) { button.title = String((error as Error).message || error); } finally { button.disabled = false; }
    }}>{ref.name}</button>)}</div>;
}
