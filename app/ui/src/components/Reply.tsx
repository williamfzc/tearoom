/**
 * Reply targets and controls for Record timelines and the shared composer.
 * This presentation layer keeps the record sequence as the only reply identity.
 */
import type { RecordDto } from "../ipc/types";
export interface ReplyTarget { seq: number; author: string; name: string; excerpt: string }

export function replyTarget(record: RecordDto, authorName = record.author): ReplyTarget {
  const content = record.content;
  const text = typeof content === "string" ? content : content.text || "";
  return { seq: record.seq, author: record.author, name: authorName, excerpt: text.split("\n").map((line) => line.trim()).find(Boolean) || "" };
}

export function jumpToRecord(container: HTMLElement | null, seq: number) {
  const node = container?.querySelector<HTMLElement>(`[data-seq="${seq}"]`);
  if (!node) return;
  const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  node.scrollIntoView({ block: "center", behavior: reduce ? "auto" : "smooth" });
  node.classList.remove("is-reply-target"); void node.offsetWidth; node.classList.add("is-reply-target");
  window.setTimeout(() => node.classList.remove("is-reply-target"), 1800);
}

export function ReplyReference({ target, onJump }: { target?: RecordDto; onJump: () => void }) {
  if (!target) return <span className="timeline-reply">In reply to an earlier message</span>;
  const content = target.content; const text = typeof content === "string" ? content : String(content.text || content.note || "");
  return <button type="button" className="reply-reference" title={text} onClick={onJump}>View original</button>;
}
