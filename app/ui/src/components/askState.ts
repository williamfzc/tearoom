// Pure helpers for structured Ask resolution state in Direct Chat and Task timelines.
import type { RecordContent, RecordDto } from "../ipc/types";

export type AskOutcome = "answered" | "skipped" | null;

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
