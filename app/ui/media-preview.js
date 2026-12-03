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

export function renderPreviewTrigger(roomId, file, { inline = false } = {}) {
  const wrap = element("div", "preview-item");
  const btn = element("button", "file-chip preview-chip", file);
  btn.type = "button";
  btn.title = `Preview ${file}`;
  const slot = element("div", "preview-slot");
  slot.hidden = true;
  wrap.append(btn, slot);

  let open = false;
  const loadAndShow = async () => {
    slot.hidden = false;
    slot.replaceChildren(element("span", "muted", "Loading preview…"));
    try {
      const key = `${roomId}:${file}`;
      const data = cache.has(key) ? cache.get(key) : await transport.roomFilePreview({ room: roomId, file });
      cache.set(key, data);
      slot.replaceChildren(buildPreviewCard(data, () => { open = false; slot.hidden = true; }));
    } catch (err) {
      slot.replaceChildren(element("p", "error", String(err?.message || err)));
    }
  };

  btn.addEventListener("click", () => {
    open = !open;
    if (open) loadAndShow();
    else slot.hidden = true;
  });
  if (inline) {
    open = true;
    loadAndShow();
  }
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
