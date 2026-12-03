// Safe inline image and sandboxed HTML walkthrough previews inside rooms/<id>/files/.
import { transport } from "./transport.js";
import { element } from "./ui.js";

const PREVIEW_EXT_RE = /\.(png|jpe?g|gif|webp|svg|html?)$/i;
const cache = new Map();

export function isPreviewableFile(name) {
  return PREVIEW_EXT_RE.test(String(name || "").trim());
}

export function findMentionedFiles(text, roomFiles) {
  const body = String(text || "");
  if (!body || !Array.isArray(roomFiles) || !roomFiles.length) return [];
  const hits = [];
  for (const file of roomFiles) {
    if (isPreviewableFile(file) && body.includes(file)) hits.push(file);
    if (hits.length >= 4) break;
  }
  return hits;
}

export function renderPreviewTrigger(roomId, file, { inline = false, slot: externalSlot = null } = {}) {
  const btn = element("button", "file-chip preview-chip");
  btn.type = "button";
  btn.title = `Preview ${file}`;
  btn.setAttribute("aria-expanded", "false");
  const chev = element("span", "preview-chip-chev", "▸");
  const left = element("span", "");
  left.style.display = "inline-flex";
  left.style.alignItems = "center";
  left.style.gap = "7px";
  left.append(chev, element("span", "mono", file));
  const hint = element("span", "preview-chip-hint", "Expand");
  btn.append(left);
  if (!externalSlot) btn.append(hint);
  const slot = externalSlot || element("div", "preview-slot");
  if (!externalSlot) slot.hidden = true;

  const isActive = () => !slot.hidden && slot.dataset.activeFile === file;
  const closeSlot = () => {
    slot.hidden = true;
    delete slot.dataset.activeFile;
    btn.setAttribute("aria-expanded", "false");
    chev.textContent = "▸";
    hint.textContent = "Expand";
  };
  const loadAndShow = async () => {
    slot.hidden = false;
    slot.dataset.activeFile = file;
    btn.setAttribute("aria-expanded", "true");
    chev.textContent = "▾";
    hint.textContent = "Hide";
    slot.replaceChildren(element("span", "muted", "Loading preview…"));
    try {
      const key = `${roomId}:${file}`;
      const data = cache.has(key) ? cache.get(key) : await transport.roomFilePreview({ room: roomId, file });
      cache.set(key, data);
      if (slot.dataset.activeFile !== file) return;
      slot.replaceChildren(buildPreviewCard(data, closeSlot));
    } catch (err) {
      if (slot.dataset.activeFile !== file) return;
      slot.replaceChildren(element("p", "error", String(err?.message || err)));
    }
  };

  btn.addEventListener("click", () => {
    if (isActive()) closeSlot();
    else loadAndShow();
  });
  if (inline) loadAndShow();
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
    img.alt = data.file || "Room image";
    img.addEventListener("click", () => openLightbox(data.file, data.dataUrl));
    card.append(img);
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
