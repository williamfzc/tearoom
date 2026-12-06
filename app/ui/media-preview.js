// Task deliverable previews for bounded media and sandboxed HTML.
import { transport } from "./transport.js";
import { element } from "./ui.js";

const PREVIEW_EXT_RE = /\.(png|jpe?g|gif|webp|svg|html?|mp4|webm)$/i;
const expandedPreviews = new Set();

export function isPreviewableFile(name) {
  return PREVIEW_EXT_RE.test(String(name || "").trim());
}

export function findMentionedFiles(text, taskFiles) {
  const body = String(text || "");
  if (!body || !Array.isArray(taskFiles) || !taskFiles.length) return [];
  const hits = [];
  for (const file of taskFiles) {
    if (isPreviewableFile(file) && body.includes(file)) hits.push(file);
    if (hits.length >= 4) break;
  }
  return hits;
}

export function renderPreviewTrigger(taskId, file, { inline = false, slot: externalSlot = null } = {}) {
  const btn = element("button", "file-chip preview-chip");
  btn.type = "button";
  btn.title = `Preview ${file}`;
  btn.setAttribute("aria-expanded", "false");
  const left = element("span", "");
  left.style.display = "inline-flex";
  left.style.alignItems = "center";
  left.style.gap = "7px";
  left.append(element("span", "mono", file));
  const hint = element("span", "preview-chip-hint", "Preview");
  btn.append(left);
  if (!externalSlot) btn.append(hint);
  const slot = externalSlot || element("div", "preview-slot");
  if (!externalSlot) slot.hidden = true;

  let revision = 0;
  const previewKey = `${taskId}:${file}`;
  const isActive = () => !slot.hidden && slot.dataset.activeFile === file;
  const closeSlot = () => {
    revision += 1;
    if (!externalSlot) expandedPreviews.delete(previewKey);
    slot.hidden = true;
    delete slot.dataset.activeFile;
    btn.setAttribute("aria-expanded", "false");
    hint.textContent = "Preview";
  };
  const loadAndShow = async () => {
    const request = ++revision;
    if (!externalSlot) expandedPreviews.add(previewKey);
    slot.hidden = false;
    slot.dataset.activeFile = file;
    btn.setAttribute("aria-expanded", "true");
    hint.textContent = "Hide";
    slot.replaceChildren(element("span", "muted", "Loading preview…"));
    try {
      const data = await transport.taskPreview({ task: taskId, file });
      if (request !== revision || slot.dataset.activeFile !== file) return;
      slot.replaceChildren(buildPreviewCard(data, closeSlot));
    } catch (err) {
      if (request !== revision || slot.dataset.activeFile !== file) return;
      slot.replaceChildren(element("p", "error", String(err?.message || err)));
    }
  };

  btn.addEventListener("click", () => {
    if (isActive()) closeSlot();
    else loadAndShow();
  });
  if (inline || (!externalSlot && expandedPreviews.has(previewKey))) loadAndShow();
  if (externalSlot) return btn;
  const wrap = element("div", "preview-item");
  wrap.append(btn, slot);
  return wrap;
}

function buildPreviewCard(data, onClose) {
  const card = element("div", "preview-card");
  const bar = element("div", "preview-bar");
  bar.append(element("span", "mono", data.file || ""));
  const close = element("button", "reply-jump", "Hide");
  close.type = "button";
  close.addEventListener("click", onClose);
  bar.append(close);
  card.append(bar);

  if (data.kind === "image" && data.dataUrl) {
    const img = document.createElement("img");
    img.className = "preview-image";
    img.src = data.dataUrl;
    img.alt = data.file || "Task image";
    img.addEventListener("click", () => openLightbox(data.file, data.dataUrl));
    card.append(img);
  } else if (data.kind === "video" && data.dataUrl) {
    const video = element("video", "preview-image");
    video.src = data.dataUrl;
    video.controls = true;
    video.preload = "metadata";
    card.append(video);
  } else if (data.kind === "html" && typeof data.html === "string") {
    const frame = document.createElement("iframe");
    frame.className = "preview-html-frame";
    frame.setAttribute("sandbox", "");
    frame.srcdoc = data.html;
    frame.title = data.file || "HTML preview";
    card.append(frame);
  } else {
    card.append(element("p", "helper-text", data.reason || `Preview unavailable (${data.size ?? 0} bytes).`));
  }
  return card;
}

function openLightbox(title, dataUrl) {
  const overlay = element("div", "preview-lightbox");
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");
  const inner = element("div", "preview-lightbox-inner");
  const head = element("div", "preview-bar");
  head.append(element("span", "mono", title || ""));
  const close = element("button", "secondary", "Close");
  close.type = "button";
  close.addEventListener("click", () => overlay.remove());
  head.append(close);
  const img = document.createElement("img");
  img.src = dataUrl;
  img.alt = title || "Preview";
  inner.append(head, img);
  overlay.append(inner);
  overlay.addEventListener("click", (e) => { if (e.target === overlay) overlay.remove(); });
  document.body.append(overlay);
  close.focus();
}
