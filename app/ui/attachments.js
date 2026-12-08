// Browser-side attachment lifecycle shared by Project and Task composers.
// Bytes are uploaded once; Records keep the returned hash-bound reference.
import { transport } from "./src/ipc/transport.ts";
import { openLightbox } from "./media-preview.js";
import { element } from "./ui.js";

const MAX_ATTACHMENT_BYTES = 16 * 1024 * 1024;
const views = new WeakMap();

async function uploadFile(scope, id, file) {
  if (!file || file.size <= 0) throw new Error("Attachment is empty");
  if (file.size > MAX_ATTACHMENT_BYTES) throw new Error("Attachment exceeds 16 MiB");
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let index = 0; index < bytes.length; index += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  const data = btoa(binary);
  const args = { name: file.name, mime: file.type || "application/octet-stream", data };
  return scope === "project"
    ? transport.projectAttachmentUpload({ project: id, ...args })
    : transport.taskAttachmentUpload({ task: id, ...args });
}

function attachmentChip(item, { onRemove, onRetry }) {
  const chip = element("div", `attachment-chip${item.status ? ` is-${item.status}` : ""}`);
  const label = item.ref?.name || item.file?.name || "Attachment";
  chip.append(element("span", "attachment-name", label));
  if (item.status === "uploading") chip.append(element("span", "muted", "Uploading…"));
  if (item.status === "error") {
    chip.append(element("span", "error", item.error || "Upload failed"));
    if (onRetry) chip.append(button("Retry", "secondary", onRetry));
  }
  const remove = button("×", "icon-button", onRemove);
  remove.setAttribute("aria-label", `Remove ${label}`);
  chip.append(remove);
  return chip;
}

export function createAttachmentController({ scope, id, input, items, onUpdate }) {
  const slot = element("div", "attachment-list");
  const feedback = element("span", "error");
  feedback.setAttribute("role", "status");
  const fileInput = document.createElement("input");
  fileInput.type = "file";
  fileInput.multiple = true;
  fileInput.hidden = true;
  const choose = element("button", "secondary", "Attach");
  choose.type = "button";
  choose.addEventListener("click", () => fileInput.click());
  const render = () => {
    slot.replaceChildren(...items.map((item) => attachmentChip(item, {
      onRemove: () => {
        const index = items.indexOf(item);
        if (index >= 0) items.splice(index, 1);
        feedback.textContent = "";
        render();
      },
      onRetry: item.status === "error" ? () => upload(item) : null,
    })));
    onUpdate();
  };
  views.set(items, render);
  const upload = async (item) => {
    item.status = "uploading"; item.error = ""; views.get(items)();
    try { item.ref = await item.upload(); item.status = "ready"; }
    catch (error) { item.status = "error"; item.error = String(error?.message || error); }
    if (item.ref && items.some((other) => other !== item && other.ref?.file === item.ref.file)) {
      const index = items.indexOf(item);
      if (index >= 0) items.splice(index, 1);
    }
    views.get(items)();
  };
  const add = (file) => {
    if (items.length >= 8 || items.reduce((sum, item) => sum + item.file.size, file.size) > 64 * 1024 * 1024) {
      feedback.textContent = "Attach up to 8 files and 64 MiB per message.";
      return;
    }
    feedback.textContent = "";
    const item = { file, status: "uploading", upload: () => uploadFile(scope, id, file) };
    items.push(item);
    upload(item);
  };
  fileInput.addEventListener("change", () => {
    const files = [...fileInput.files];
    fileInput.value = "";
    files.forEach(add);
  });
  input?.addEventListener("paste", (event) => {
    const images = [...(event.clipboardData?.files || [])].filter((file) => file.type.startsWith("image/"));
    if (!images.length || event.clipboardData?.getData("text/plain")) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    images.forEach(add);
  }, true);
  input?.addEventListener("dragover", (event) => event.preventDefault(), true);
  input?.addEventListener("drop", (event) => {
    if (!event.dataTransfer?.files.length) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    [...event.dataTransfer.files].forEach(add);
  }, true);
  queueMicrotask(render);
  return {
    input: fileInput, choose, slot, feedback, refresh: () => views.get(items)(),
    refs: () => items.flatMap((item) => item.ref ? [item.ref] : []),
    clearSent(refs) {
      for (let index = items.length - 1; index >= 0; index--) {
        if (refs.includes(items[index].ref)) items.splice(index, 1);
      }
      views.get(items)();
    },
  };
}

export function renderAttachmentLinks(scope, id, refs) {
  if (!Array.isArray(refs) || !refs.length) return null;
  const list = element("div", "attachment-links");
  for (const ref of refs) {
    const link = element("button", "file-chip attachment-link", ref.name || ref.file || "Attachment");
    link.type = "button";
    link.addEventListener("click", async () => {
      link.disabled = true;
      try {
        const data = scope === "project"
          ? await transport.projectFilePreview({ project: id, file: ref.file, mime: ref.mime })
          : await transport.taskPreview({ task: id, file: ref.file, mime: ref.mime });
        if (data.kind === "download") {
          download(dataUrlBlob(data.dataUrl, data.mime || ref.mime), ref.name || ref.file);
        } else if (data.dataUrl) {
          openLightbox(ref.name || ref.file, data.dataUrl);
        } else if (data.text || data.html) {
          const blob = new Blob([data.text || data.html], { type: ref.mime || "text/plain" });
          download(blob, ref.name || ref.file);
        } else {
          throw new Error(data.reason || "Preview unavailable");
        }
      } catch (error) {
        link.title = String(error?.message || error);
      } finally { link.disabled = false; }
    });
    list.append(link);
  }
  return list;
}

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url; anchor.download = name; anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

function dataUrlBlob(dataUrl, mime) {
  const encoded = String(dataUrl).split(",")[1] || "";
  const binary = atob(encoded);
  const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
  return new Blob([bytes], { type: mime || "application/octet-stream" });
}

function button(text, className, action) {
  const node = element("button", className, text);
  node.type = "button";
  node.addEventListener("click", action);
  return node;
}
