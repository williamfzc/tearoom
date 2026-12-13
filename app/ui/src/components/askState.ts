// Pure helpers for structured Ask resolution state and default Composer reply binding in Direct Chat and Task timelines.
import type { OpenAsk, RecordContent, RecordDto } from "../ipc/types";
import type { ReplyTarget } from "./Reply";

export type AskOutcome = "answered" | "skipped" | null;
export interface EffectiveReplyTarget {
  target: ReplyTarget;
  source: "manual" | "ask";
}

function objectContent(record: RecordDto): (RecordContent & Record<string, unknown>) | null {
  return typeof record.content === "object" && record.content !== null
    ? (record.content as RecordContent & Record<string, unknown>)
    : null;
}

export function isAskSkipRecord(record: RecordDto): boolean {
  const content = objectContent(record);
  if (!content) return false;
  if (content.ask_action === "skip") return true;
  const mentions = Array.isArray(content.mentions) ? content.mentions : [];
  return content.quiet === true && mentions.length === 0 && String(content.text ?? "").trim() === "Skipped";
}

export function resolveAskOutcome(askSeq: number, records: RecordDto[]): AskOutcome {
  let sawSkip = false;
  for (const record of records) {
    if (record.author !== "owner") continue;
    const content = objectContent(record);
    if (!content || content.reply_to !== askSeq) continue;
    if (!isAskSkipRecord(record)) return "answered";
    sawSkip = true;
  }
  return sawSkip ? "skipped" : null;
}

export function resolveActiveAskIndex(
  openAsks: readonly OpenAsk[],
  activeSeq?: number | null,
  fallbackIndex = 0,
): number {
  if (!openAsks.length) return -1;
  if (activeSeq != null) {
    const idx = openAsks.findIndex((ask) => ask.seq === activeSeq);
    if (idx >= 0) return idx;
  }
  return Math.max(0, Math.min(fallbackIndex, openAsks.length - 1));
}

export function resolveActiveOpenAsk(
  openAsks: readonly OpenAsk[],
  options: { activeSeq?: number | null; fallbackIndex?: number; defaultSide?: "first" | "last" } = {},
): OpenAsk | null {
  if (!openAsks.length) return null;
  const { activeSeq, fallbackIndex, defaultSide = "first" } = options;
  if (activeSeq != null) {
    const found = openAsks.find((ask) => ask.seq === activeSeq);
    if (found) return found;
  }
  if (typeof fallbackIndex === "number") {
    const clamped = Math.max(0, Math.min(fallbackIndex, openAsks.length - 1));
    return openAsks[clamped] ?? null;
  }
  return defaultSide === "last" ? openAsks[openAsks.length - 1]! : openAsks[0]!;
}

export function askReplyTarget(
  ask: OpenAsk,
  names?: ReadonlyMap<string, string>,
  record?: RecordDto,
): ReplyTarget {
  const authorName = ask.author === "owner" ? "You" : names?.get(ask.author) || ask.author;
  const recordText = record
    ? (typeof record.content === "string" ? record.content : record.content.text || "")
    : "";
  const raw = ask.text || ask.questions?.[0]?.question || recordText || "";
  const excerpt = raw.split("\n").map((line) => line.trim()).find(Boolean) || "";
  return { seq: ask.seq, author: ask.author, name: authorName, excerpt };
}

export function resolveEffectiveReplyTarget(input: {
  manualReply: ReplyTarget | null;
  defaultAskReply: ReplyTarget | null;
  dismissedAskSeq: number | null;
}): EffectiveReplyTarget | null {
  if (input.manualReply) {
    return { target: input.manualReply, source: "manual" };
  }
  if (input.defaultAskReply && input.defaultAskReply.seq !== input.dismissedAskSeq) {
    return { target: input.defaultAskReply, source: "ask" };
  }
  return null;
}
