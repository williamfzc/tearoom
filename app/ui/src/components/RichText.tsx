/**
 * Safe React renderer for the small Markdown subset used in Record text.
 * Links are restricted to HTTP(S); all other content remains text nodes.
 */
import type { ReactNode } from "react";

export function RichText({ text, className }: { text: string; className?: string }) {
  const blocks = String(text || "").split(/```([^\n]*)\n([\s\S]*?)```/g);
  const output: ReactNode[] = [];
  for (let index = 0; index < blocks.length; index += 3) {
    if (blocks[index]) output.push(...renderBlocks(blocks[index]!, `b${index}`));
    if (index + 2 < blocks.length) output.push(<pre key={`code-${index}`}><code>{blocks[index + 2]}</code></pre>);
  }
  return <div className={className}>{output}</div>;
}

function renderBlocks(text: string, key: string): ReactNode[] {
  const output: ReactNode[] = []; let para: string[] = []; let listTag: "ul" | "ol" | null = null; let list: ReactNode[] = [];
  const flushPara = () => { if (para.length) output.push(<p key={`${key}-p-${output.length}`}>{renderInline(para.join("\n"), `${key}-pi-${output.length}`)}</p>); para = []; };
  const flushList = () => { if (listTag) { const Tag = listTag; output.push(<Tag key={`${key}-l-${output.length}`} className="md-list">{list}</Tag>); } list = []; listTag = null; };
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) { flushPara(); flushList(); continue; }
    const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (heading) { flushPara(); flushList(); const Tag = heading[1]!.length === 1 ? "h2" : heading[1]!.length === 2 ? "h3" : "h4"; output.push(<Tag key={`${key}-h-${output.length}`} className="md-h">{renderInline(heading[2]!, `${key}-hi-${output.length}`)}</Tag>); continue; }
    const ul = line.match(/^\s*[-*]\s+(?:\[([ xX])\]\s+)?(.+)$/); const ol = line.match(/^\s*\d+\.\s+(.+)$/);
    if (ul || ol) { flushPara(); const tag = ul ? "ul" : "ol"; if (listTag !== tag) flushList(); listTag = tag; const source = ul ? ul[2]! : ol![1]!; const checked = ul?.[1]; list.push(<li key={`${key}-li-${list.length}`} className={checked === undefined ? undefined : "md-task-item"}>{checked !== undefined && <span className={`md-check${checked.toLowerCase() === "x" ? " checked" : ""}`} aria-hidden="true">{checked.toLowerCase() === "x" ? "✓" : ""}</span>}{renderInline(source, `${key}-in-${list.length}`)}</li>); continue; }
    flushList(); para.push(line);
  }
  flushPara(); flushList(); return output;
}

function renderInline(text: string, key: string): ReactNode[] {
  const token = /(`[^`]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*|\[[^\]\n]+\]\([^)\s\n]+\))/g; const output: ReactNode[] = []; let last = 0; let index = 0;
  for (const match of text.matchAll(token)) {
    const start = match.index!; if (start > last) output.push(...lineBreaks(text.slice(last, start), `${key}-${index++}`));
    const raw = match[0]!; let node: ReactNode = raw;
    if (raw.startsWith("`")) node = <code>{raw.slice(1, -1)}</code>;
    else if (raw.startsWith("**")) node = <strong>{raw.slice(2, -2)}</strong>;
    else if (raw.startsWith("*")) node = <em>{raw.slice(1, -1)}</em>;
    else { const link = raw.match(/^\[([^\]]+)\]\(([^)]+)\)$/); if (link && /^https?:\/\//i.test(link[2]!)) node = <a href={link[2]} target="_blank" rel="noopener noreferrer">{link[1]}</a>; }
    output.push(<span key={`${key}-t-${index++}`}>{node}</span>); last = start + raw.length;
  }
  if (last < text.length) output.push(...lineBreaks(text.slice(last), `${key}-${index}`)); return output;
}

function lineBreaks(text: string, key: string): ReactNode[] { return text.split("\n").flatMap((line, index) => [ ...(index ? [<br key={`${key}-br-${index}`} />] : []), <span key={`${key}-text-${index}`}>{line}</span> ]); }
