/**
 * Attachment controls for shared Record composers and timeline Records.
 * Upload state stays local to the composer; Records retain only file refs.
 */
import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import type { AttachmentRef } from "../ipc/types";
import type { Editor } from "@tiptap/core";
import { transport } from "../ipc/transport";
import { openLightbox, type PreviewTarget } from "./MediaPreview";

interface Item { id: number; file: File; status: "uploading" | "ready" | "error"; error?: string; ref?: AttachmentRef }
export interface AttachmentHandle { refs(): AttachmentRef[]; clearSent(refs: AttachmentRef[]): void; trigger(): void }
export interface AttachmentState { total: number; ready: number; waiting: number }
interface Props { scope: "project" | "task"; id: string; name: string; editor: Editor | null; onChange(state: AttachmentState): void }
const MAX_FILE = 16 * 1024 * 1024;

export const Attachments = forwardRef<AttachmentHandle, Props>(function Attachments({ scope, id, name, editor, onChange }, ref) {
  const [items, setItems] = useState<Item[]>([]); const [feedback, setFeedback] = useState(""); const input = useRef<HTMLInputElement>(null); const nextId = useRef(1);
  useImperativeHandle(ref, () => ({ refs: () => items.flatMap((item) => item.ref ? [item.ref] : []), clearSent: (refs) => setItems((current) => current.filter((item) => !item.ref || !refs.includes(item.ref))), trigger: () => input.current?.click() }), [items]);
  const upload = async (file: File, retry?: Item) => {
    if (!file.size) { setFeedback("Attachment is empty"); return; }
    if (file.size > MAX_FILE) { setFeedback("Attachment exceeds 16 MiB"); return; }
    const item: Item = retry ?? { id: nextId.current++, file, status: "uploading" };
    setItems((current) => retry ? current.map((entry) => entry.id === retry.id ? { ...entry, status: "uploading", error: undefined } : entry) : [...current, item]);
    setFeedback("");
    try {
      const bytes = new Uint8Array(await file.arrayBuffer()); let binary = "";
      for (let offset = 0; offset < bytes.length; offset += 0x8000) binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
      const args = { name: file.name, mime: file.type || "application/octet-stream", data: btoa(binary) };
      const uploaded = scope === "project" ? await transport.projectAttachmentUpload({ project: id, ...args }) : await transport.taskAttachmentUpload({ task: id, ...args });
      const attachment = uploaded as AttachmentRef;
      setItems((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: "ready", ref: attachment } : entry));
    } catch (error) { setItems((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: "error", error: String((error as Error).message || error) } : entry)); }
  };
  const add = (files: File[]) => {
    if (items.length + files.length > 8 || [...items.map((item) => item.file.size), ...files.map((file) => file.size)].reduce((sum, size) => sum + size, 0) > 64 * 1024 * 1024) { setFeedback("Attach up to 8 files and 64 MiB per message."); return; }
    files.forEach((file) => void upload(file));
  };
  const ready = items.filter((item) => item.status === "ready").length;
  useLayoutEffect(() => onChange({ total: items.length, ready, waiting: items.length - ready }), [items.length, ready, onChange]);
  return <>
    {items.length > 0 && <div className="attachment-list">{items.map((item, index) => <div className={`attachment-chip is-${item.status}`} key={item.id}>
      <span className="attachment-name">{item.ref?.name || item.file.name}</span>{item.status === "uploading" && <span className="muted">Uploading…</span>}{item.error && <span className="error">{item.error}</span>}
      {item.status === "error" && <button type="button" className="secondary" onClick={() => void upload(item.file, item)}>Retry</button>}
      <button type="button" className="icon-button" aria-label={`Remove ${item.file.name}`} onClick={() => setItems((current) => current.filter((_, i) => i !== index))}>×</button>
    </div>)}</div>}
    {feedback && <span className="error" role="status">{feedback}</span>}
    <input ref={input} id={`${name}-files`} type="file" multiple hidden onChange={(event) => { add(Array.from(event.currentTarget.files || [])); event.currentTarget.value = ""; }} />
    {editor && <AttachmentEvents editor={editor} onFiles={add} />}
  </>;
});

function AttachmentEvents({ editor, onFiles }: { editor: Editor; onFiles(files: File[]): void }) {
  useEffect(() => {
    const dom = editor.view.dom;
    const paste = (event: Event) => { const e = event as ClipboardEvent; const files = Array.from(e.clipboardData?.files || []).filter((file) => file.type.startsWith("image/")); if (files.length && !e.clipboardData?.getData("text/plain")) { e.preventDefault(); e.stopImmediatePropagation(); onFiles(files); } };
    const dragover = (event: Event) => event.preventDefault();
    const drop = (event: Event) => { const e = event as DragEvent; if (e.dataTransfer?.files.length) { e.preventDefault(); e.stopImmediatePropagation(); onFiles(Array.from(e.dataTransfer.files)); } };
    dom.addEventListener("paste", paste, true); dom.addEventListener("dragover", dragover, true); dom.addEventListener("drop", drop, true);
    return () => { dom.removeEventListener("paste", paste, true); dom.removeEventListener("dragover", dragover, true); dom.removeEventListener("drop", drop, true); };
  }, [editor, onFiles]);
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

export function AttachmentLinks({ scope, id, refs, onOpenFile }: { scope: "project" | "task"; id: string; refs: AttachmentRef[]; onOpenFile?: (target: PreviewTarget) => void }) {
  if (!refs.length) return null;
  return <div className="attachment-links">{refs.map((ref) => <button type="button" className="file-chip attachment-link" key={`${ref.name}:${ref.file}`} onClick={async (event) => {
    const button = event.currentTarget; button.disabled = true;
    try { const result: any = scope === "project" ? await transport.projectFilePreview({ project: id, file: ref.file, mime: ref.mime }) : await transport.taskPreview({ task: id, file: ref.file, mime: ref.mime });
      if (result.kind === "download" && result.dataUrl) downloadBlob(dataUrlBlob(result.dataUrl, result.mime || ref.mime), ref.name);
      else if (result.dataUrl) openLightbox(ref.name, result.dataUrl);
      else if ((result.text || result.html) && onOpenFile) onOpenFile({ scope, id, file: ref.file, mime: ref.mime, title: ref.name });
      else if (result.text || result.html) downloadBlob(new Blob([result.text || result.html], { type: ref.mime || "text/plain" }), ref.name);
      else throw new Error(result.reason || "Preview unavailable");
    } catch (error) { button.title = String((error as Error).message || error); } finally { button.disabled = false; }
  }}>{ref.name}</button>)}</div>;
}
