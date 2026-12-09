/**
 * Safe React renderer for the small Markdown subset used in Record text.
 * Links are restricted to HTTP(S) and workspace #N Task references.
 */
import type { ReactNode } from "react";
import type { TaskSummary } from "../ipc/types";
import { taskStatusLabels } from "../presentation";

export interface TaskLinkProps {
  tasks?: TaskSummary[];
  onTask?: (id: string) => void;
}

export function RichText({ text, className, ...links }: TaskLinkProps & { text: string; className?: string }) {
  const fences = /^ {0,3}((`|~)\2{2,})[^\n]*\n([\s\S]*?)(?:^ {0,3}\1\2*[ \t]*\r?$|(?![\s\S]))/gm;
  const output: ReactNode[] = [];
  let end = 0;
  for (const match of text.matchAll(fences)) {
    output.push(...renderBlocks(text.slice(end, match.index), `b${end}`, links));
    output.push(<pre key={`code-${match.index}`}><code>{match[3]}</code></pre>);
    end = match.index + match[0].length;
  }
  output.push(...renderBlocks(text.slice(end), `b${end}`, links));
  return <div className={className}>{output}</div>;
}

function renderBlocks(text: string, key: string, ctx: TaskLinkProps): ReactNode[] {
  const output: ReactNode[] = []; let para: string[] = []; let listTag: "ul" | "ol" | null = null; let list: ReactNode[] = [];
  const flushPara = () => { if (para.length) output.push(<p key={`${key}-p-${output.length}`}>{renderInline(para.join("\n"), `${key}-pi-${output.length}`, ctx)}</p>); para = []; };
  const flushList = () => { if (listTag) { const Tag = listTag; output.push(<Tag key={`${key}-l-${output.length}`} className="md-list">{list}</Tag>); } list = []; listTag = null; };
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed) { flushPara(); flushList(); continue; }
    const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (heading) { flushPara(); flushList(); const Tag = heading[1]!.length === 1 ? "h2" : heading[1]!.length === 2 ? "h3" : "h4"; output.push(<Tag key={`${key}-h-${output.length}`} className="md-h">{renderInline(heading[2]!, `${key}-hi-${output.length}`, ctx)}</Tag>); continue; }
    const ul = line.match(/^\s*[-*]\s+(?:\[([ xX])\]\s+)?(.+)$/); const ol = line.match(/^\s*\d+\.\s+(.+)$/);
    if (ul || ol) { flushPara(); const tag = ul ? "ul" : "ol"; if (listTag !== tag) flushList(); listTag = tag; const source = ul ? ul[2]! : ol![1]!; const checked = ul?.[1]; list.push(<li key={`${key}-li-${list.length}`} className={checked === undefined ? undefined : "md-task-item"}>{checked !== undefined && <span className={`md-check${checked.toLowerCase() === "x" ? " checked" : ""}`} aria-hidden="true">{checked.toLowerCase() === "x" ? "✓" : ""}</span>}{renderInline(source, `${key}-in-${list.length}`, ctx)}</li>); continue; }
    flushList(); para.push(line);
  }
  flushPara(); flushList(); return output;
}

function matchTaskLink(before: string, num: string, { tasks, onTask }: TaskLinkProps): ReactNode | null {
  if (!tasks?.length || !onTask) return null;
  if (before && !/[\s([{"'，。；：、（【“‘\p{Script=Han}]$/u.test(before)) return null;
  if (/(?:^|\b)(?:pr|commit|step|line)\**[^\S\n]*$/i.test(before)) return null;
  const task = tasks.find((item) => String(item.number) === num);
  if (!task) return null;
  return <button type="button" className="task-link" data-task-id={task.id}
    title={`#${task.number} ${task.title} · ${taskStatusLabels[task.status] || task.status}`}
    onClick={() => onTask(task.id)}>#{num}</button>;
}

function renderInline(text: string, key: string, ctx: TaskLinkProps, prefix = ""): ReactNode[] {
  const token = /((`+)(?!`)[^\n]*?\2(?!`)|\*\*[^*\n]+\*\*|\*[^*\n]+\*|\[[^\]\n]+\]\([^)\s\n]+\)|#\d+\b)/g;
  const output: ReactNode[] = []; let last = 0; let index = 0;
  for (const match of text.matchAll(token)) {
    const start = match.index!; if (start > last) output.push(...lineBreaks(text.slice(last, start), `${key}-${index++}`));
    const raw = match[0]!; let node: ReactNode = raw;
    if (match[2]) node = <code>{raw.slice(match[2].length, -match[2].length)}</code>;
    else if (raw.startsWith("*")) {
      const width = raw.startsWith("**") ? 2 : 1;
      const Tag = width === 2 ? "strong" : "em";
      node = <Tag>{renderInline(raw.slice(width, -width), `${key}-em-${index}`, ctx, prefix + text.slice(0, start))}</Tag>;
    } else if (raw.startsWith("#")) node = matchTaskLink(prefix + text.slice(0, start), raw.slice(1), ctx) ?? raw;
    else { const link = raw.match(/^\[([^\]]+)\]\(([^)]+)\)$/); if (link && /^https?:\/\//i.test(link[2]!)) node = <a href={link[2]} target="_blank" rel="noopener noreferrer">{link[1]}</a>; }
    output.push(<span key={`${key}-t-${index++}`}>{node}</span>); last = start + raw.length;
  }
  if (last < text.length) output.push(...lineBreaks(text.slice(last), `${key}-${index}`)); return output;
}

function lineBreaks(text: string, key: string): ReactNode[] { return text.split("\n").flatMap((line, index) => [ ...(index ? [<br key={`${key}-br-${index}`} />] : []), <span key={`${key}-text-${index}`}>{line}</span> ]); }
