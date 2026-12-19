// Pure HTTP(S) link extraction and formatting helpers for the Task Links tab.
// Deduplicates URLs across Goal and Records while preserving Markdown labels and sources.
import type { BotSummary, RecordDto } from "../../ipc/types";
import type { LinkPreview } from "../../ipc/commands";

export interface TaskLinkSource {
  seq: number | null;
  author: string;
  sourceKind: "goal" | "record";
}

export interface TaskLinkEntry {
  url: string;
  domain: string;
  title?: string;
  firstSeq: number | null;
  lastSeq: number | null;
  sources: TaskLinkSource[];
  count: number;
}

const MD_LINK_RE = /\[([^\]\n]+)\]\((https?:\/\/[^\s)<>]+)\)/gi;
const BARE_URL_RE = /https?:\/\/[^\s<>()[\]"'`]+(?:\([^\s<>()[\]]*\)[^\s<>()[\]"'`]*)*/gi;

function trimUrlTrailing(raw: string): string {
  let url = raw.trim();
  while (url.length > 0 && /[.,;:!?'"，。；：！？）》】」』]/.test(url[url.length - 1]!)) {
    url = url.slice(0, -1);
  }
  let opens = 0;
  let closes = 0;
  for (const ch of url) {
    if (ch === "(") opens += 1;
    else if (ch === ")") closes += 1;
  }
  while (closes > opens && url.endsWith(")")) {
    url = url.slice(0, -1);
    closes -= 1;
  }
  return url;
}

function normalizeUrl(raw: string): { url: string; domain: string } | null {
  const cleaned = trimUrlTrailing(raw);
  try {
    const parsed = new URL(cleaned);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    if (!parsed.hostname) return null;
    const normalized = parsed.toString();
    const out = parsed.pathname === "/" && !parsed.search && !parsed.hash && !cleaned.endsWith("/")
      ? normalized.slice(0, -1)
      : normalized;
    return { url: out, domain: parsed.hostname.replace(/^www\./i, "") };
  } catch {
    return null;
  }
}

function isBareUrlLabel(label: string, url: string): boolean {
  const trimmed = label.trim();
  if (!trimmed) return true;
  if (/^https?:\/\//i.test(trimmed)) return true;
  const cleanLabel = trimmed.replace(/\/$/, "");
  const cleanUrl = url.replace(/\/$/, "");
  return cleanLabel === cleanUrl;
}

function stripCodeBlocks(text: string): string {
  return text.replace(/```[\s\S]*?```/g, " ");
}

function recordTexts(record: RecordDto): string[] {
  const content = record.content;
  if (typeof content === "string") return [content];
  if (!content || typeof content !== "object") return [];
  const parts: string[] = [];
  if (typeof content.text === "string" && content.text) parts.push(content.text);
  const ask = content.ask;
  if (ask && typeof ask === "object" && typeof (ask as { text?: unknown }).text === "string") {
    parts.push((ask as { text: string }).text);
  }
  if (typeof content.prompt === "string" && content.prompt) parts.push(content.prompt);
  return parts;
}

function scanText(
  text: string,
  source: TaskLinkSource,
  map: Map<string, TaskLinkEntry>,
) {
  const safe = stripCodeBlocks(text);
  const mdRanges: Array<[number, number]> = [];

  const add = (rawUrl: string, label?: string) => {
    const norm = normalizeUrl(rawUrl);
    if (!norm) return;
    const cleanLabel = label && !isBareUrlLabel(label, norm.url) ? label.trim() : undefined;
    const existing = map.get(norm.url);
    if (existing) {
      existing.count += 1;
      if (!existing.title && cleanLabel) existing.title = cleanLabel;
      if (source.seq !== null) {
        existing.firstSeq = existing.firstSeq === null ? source.seq : Math.min(existing.firstSeq, source.seq);
        existing.lastSeq = existing.lastSeq === null ? source.seq : Math.max(existing.lastSeq, source.seq);
      }
      if (!existing.sources.some((s) => s.sourceKind === source.sourceKind && s.seq === source.seq)) {
        existing.sources.push(source);
      }
      return;
    }
    map.set(norm.url, {
      url: norm.url,
      domain: norm.domain,
      title: cleanLabel,
      firstSeq: source.seq,
      lastSeq: source.seq,
      sources: [source],
      count: 1,
    });
  };

  MD_LINK_RE.lastIndex = 0;
  for (const match of safe.matchAll(MD_LINK_RE)) {
    const start = match.index ?? 0;
    mdRanges.push([start, start + match[0].length]);
    add(match[2]!, match[1]);
  }

  BARE_URL_RE.lastIndex = 0;
  for (const match of safe.matchAll(BARE_URL_RE)) {
    const start = match.index ?? 0;
    const end = start + match[0].length;
    if (mdRanges.some(([a, b]) => start >= a && end <= b)) continue;
    add(match[0]);
  }
}

export function extractLinks(description: string | undefined, records: RecordDto[]): TaskLinkEntry[] {
  const map = new Map<string, TaskLinkEntry>();
  if (description) {
    scanText(description, { seq: null, author: "Goal", sourceKind: "goal" }, map);
  }
  for (const record of records) {
    const source: TaskLinkSource = { seq: record.seq, author: record.author, sourceKind: "record" };
    for (const text of recordTexts(record)) {
      scanText(text, source, map);
    }
  }
  return Array.from(map.values()).sort((a, b) => {
    const aSeq = a.lastSeq ?? -1;
    const bSeq = b.lastSeq ?? -1;
    if (bSeq !== aSeq) return bSeq - aSeq;
    return a.url.localeCompare(b.url);
  });
}

export function formatLinkPath(url: string): string {
  try {
    const parsed = new URL(url);
    const domain = parsed.hostname.replace(/^www\./i, "");
    const path = parsed.pathname === "/" ? "" : parsed.pathname;
    const raw = `${domain}${path}`;
    return raw.length > 68 ? `${raw.slice(0, 67)}…` : raw;
  } catch {
    return url;
  }
}

export function formatLinkTitle(entry: TaskLinkEntry, preview?: LinkPreview | null): string {
  if (preview?.title?.trim()) return preview.title.trim();
  if (entry.title?.trim()) return entry.title.trim();
  return formatLinkPath(entry.url);
}

export function formatLinkSource(source: TaskLinkSource, bots: BotSummary[]): string {
  if (source.sourceKind === "goal") return "Goal";
  const who = source.author === "owner"
    ? "You"
    : `@${bots.find((bot) => bot.id === source.author)?.name || source.author}`;
  return source.seq === null ? who : `${who} · e${source.seq}`;
}
