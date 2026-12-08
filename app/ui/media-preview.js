// Task deliverable previews for bounded media, text/Markdown, and sandboxed HTML.
import { onAppearanceChange, resolvedAppearance } from "./appearance.js";
import { transport } from "./src/ipc/transport.ts";
import { element, renderRichText } from "./ui.js";

const PREVIEW_EXT_RE = /\.(png|jpe?g|gif|webp|svg|html?|md|markdown|txt|log|json|mp4|webm)$/i;
const expandedPreviews = new Set();
const htmlSources = new WeakMap();

export function fileName(file) {
  return typeof file === "string" ? file : (file?.name || file?.path || file?.file || "");
}

export function isPreviewableFile(name) {
  return PREVIEW_EXT_RE.test(String(name || "").trim());
}

export function findMentionedFiles(text, taskFiles) {
  const body = String(text || "");
  if (!body || !Array.isArray(taskFiles) || !taskFiles.length) return [];
  const hits = [];
  for (const file of taskFiles) {
    const name = fileName(file);
    if (isPreviewableFile(name) && body.includes(name)) hits.push(name);
    if (hits.length >= 4) break;
  }
  return hits;
}

export function renderPreviewTrigger(taskId, file) {
  const name = fileName(file);
  if (!name) return element("span", "muted", "Unnamed file");
  const btn = element("button", "file-chip preview-chip");
  btn.type = "button";
  btn.title = isPreviewableFile(name) ? `Preview ${name}` : `Open the files folder for ${name}`;
  btn.setAttribute("aria-expanded", "false");
  const left = element("span", "");
  left.style.display = "inline-flex";
  left.style.alignItems = "center";
  left.style.gap = "7px";
  left.append(element("span", "mono", name));
  const hint = element("span", "preview-chip-hint", isPreviewableFile(name) ? "Preview" : "Open folder");
  btn.append(left, hint);
  const slot = element("div", "preview-slot");
  slot.hidden = true;

  let revision = 0;
  const previewKey = `${taskId}:${name}`;
  const closeSlot = () => {
    revision += 1;
    expandedPreviews.delete(previewKey);
    slot.hidden = true;
    btn.setAttribute("aria-expanded", "false");
    hint.textContent = isPreviewableFile(name) ? "Preview" : "Open folder";
  };
  const loadAndShow = async () => {
    if (!isPreviewableFile(name)) return;
    const request = ++revision;
    expandedPreviews.add(previewKey);
    slot.hidden = false;
    btn.setAttribute("aria-expanded", "true");
    hint.textContent = "Hide";
    slot.replaceChildren(element("span", "muted", "Loading preview…"));
    try {
      const data = await transport.taskPreview({ task: taskId, file: name });
      if (request !== revision) return;
      slot.replaceChildren(buildPreviewCard(data, taskId));
    } catch (err) {
      if (request !== revision) return;
      slot.replaceChildren(element("p", "error", String(err?.message || err)));
    }
  };

  btn.addEventListener("click", () => {
    if (!isPreviewableFile(name)) {
      transport.taskFilesOpen({ task: taskId }).catch(() => {});
      return;
    }
    if (slot.hidden) loadAndShow();
    else closeSlot();
  });
  if (expandedPreviews.has(previewKey)) loadAndShow();
  const wrap = element("div", "preview-item");
  wrap.append(btn, slot);
  return wrap;
}

function themedHtml(html) {
  // Only set the embedded document's UA color scheme; author CSS and explicit
  // backgrounds still win. Insert after the doctype/html/head opening so a
  // full document keeps its standards mode and existing head order.
  const meta = `<meta name="color-scheme" content="${resolvedAppearance()}">`;
  const head = /<head(?:\s[^>]*)?>/i.exec(html);
  const root = /<html(?:\s[^>]*)?>/i.exec(html);
  const doctype = /^\s*<!doctype[^>]*>/i.exec(html);
  const landmark = head || root || doctype;
  const at = landmark ? landmark.index + landmark[0].length : 0;
  return html.slice(0, at) + meta + html.slice(at);
}

onAppearanceChange(() => {
  for (const frame of document.querySelectorAll("iframe.preview-html-frame")) {
    const source = htmlSources.get(frame);
    if (source != null) frame.srcdoc = themedHtml(source);
  }
});

function buildPreviewCard(data, taskId) {
  const card = element("div", "preview-card");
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
    frame.srcdoc = themedHtml(data.html);
    htmlSources.set(frame, data.html);
    frame.title = data.file || "HTML preview";
    card.append(frame);
  } else if (data.kind === "text" && typeof data.text === "string") {
    if (/\.(md|markdown)$/i.test(String(data.file || ""))) {
      const md = element("div", "preview-markdown");
      renderRichText(md, data.text);
      card.append(md);
    } else {
      card.append(element("pre", "preview-text", data.text));
    }
  } else {
    card.append(element("p", "helper-text", data.reason || `Preview unavailable (${data.size ?? 0} bytes).`));
    const open = element("button", "secondary", "Open files folder");
    open.type = "button";
    open.addEventListener("click", () => transport.taskFilesOpen({ task: taskId }).catch(() => {}));
    card.append(open);
  }
  return card;
}

export function openLightbox(title, dataUrl) {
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
