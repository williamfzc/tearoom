// Shared reply metadata for loaded Records: compact targets, jump controls,
// and composer chips. No history is fetched and no quoted body is synthesized.
import { element } from "./ui.js";

const validSeq = (value) => {
  const seq = Number(value);
  return Number.isSafeInteger(seq) && seq > 0 ? seq : null;
};

function recordText(record) {
  const content = record?.content;
  return typeof content === "string" ? content : (content?.text || content?.note || "");
}

function replyExcerpt(record) {
  return String(recordText(record)).split("\n").map((line) => line.trim()).find(Boolean) || "";
}

export function replyTarget(record, authorName = record?.author) {
  const seq = validSeq(record?.seq);
  if (!seq) return null;
  return { seq, author: record.author || "", name: authorName || record.author || "", excerpt: replyExcerpt(record) };
}

export function replyReference(value, target, onJump) {
  const seq = validSeq(value);
  if (!seq || !target) return element("span", "timeline-reply", "In reply to an earlier message");
  const control = element("button", "reply-reference", "View original");
  control.type = "button";
  const excerpt = replyExcerpt(target);
  if (excerpt) control.title = excerpt;
  control.addEventListener("click", onJump);
  return control;
}

export function jumpToRecord(container, value) {
  const seq = validSeq(value);
  const node = seq && container?.querySelector(`[data-seq="${seq}"]`);
  if (!node) return;
  const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  node.scrollIntoView({ block: "center", behavior: reduce ? "auto" : "smooth" });
  node.classList.remove("is-reply-target");
  void node.offsetWidth;
  node.classList.add("is-reply-target");
  clearTimeout(node.replyHighlightTimer);
  node.replyHighlightTimer = setTimeout(() => node.classList.remove("is-reply-target"), 1800);
}

export function replyChip(target, onCancel) {
  const box = element("span", "reply-target");
  const author = target.author === "owner" ? "You" : `@${target.name}`;
  box.append(
    element("span", "reply-target-label", `Replying to ${author}`),
    element("span", "reply-target-excerpt", target.excerpt || "Original message unavailable"),
  );
  const cancel = element("button", "reply-target-cancel", "×");
  cancel.type = "button";
  cancel.title = "Cancel reply";
  cancel.setAttribute("aria-label", "Cancel reply");
  cancel.addEventListener("click", onCancel);
  box.append(cancel);
  return box;
}
