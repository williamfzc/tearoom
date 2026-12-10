/**
 * Safe React renderer for the small Markdown subset used in Record text.
 * Links are restricted to HTTP(S) and workspace #N Task references.
 */
import type { ReactNode } from "react";
import type { TaskSummary } from "../ipc/types";
import { taskStatusLabels } from "../presentation";
import { Icon } from "./Icon";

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

interface ListBlock {
  tag: "ul" | "ol";
  start: number;
  items: { checked?: string; content: ReactNode; children: ListBlock[] }[];
}

interface ParsedItem {
  tag: "ul" | "ol";
  start: number;
  checked?: string;
  content: string;
  indent: number;
}

// The first item's number becomes <ol start>; later numbers are cosmetic
// (HTML renumbers <li>s), so a list split by a paragraph or fence resumes at
// its source number. Blank lines and deeper indentation keep one list.
function parseItem(line: string): ParsedItem | null {
  const ul = line.match(/^(\s*)[-*]\s+(?:\[([ xX])\]\s+)?(.+)$/);
  const ol = line.match(/^(\s*)(\d+)\.\s+(.+)$/);
  const match = ul ?? ol;
  if (!match) return null;
  return { tag: ul ? "ul" : "ol", start: ol ? Number(ol[2]) : 1, checked: ul?.[2], content: match[3]!, indent: match[1]!.length };
}

function renderBlocks(text: string, key: string, ctx: TaskLinkProps): ReactNode[] {
  const output: ReactNode[] = []; let para: string[] = []; let roots: ListBlock[] = []; let open: { block: ListBlock; indent: number }[] = []; let itemKey = 0;
  const flushPara = () => { if (para.length) output.push(<p key={`${key}-p-${output.length}`}>{renderInline(para.join("\n"), `${key}-pi-${output.length}`, ctx)}</p>); para = []; };
  const flushLists = () => { for (const block of roots) output.push(renderList(block, `${key}-l-${output.length}`)); roots = []; open = []; };
  const pushItem = (item: ParsedItem) => {
    let top = open[open.length - 1];
    if (top && item.indent > top.indent) {
      const block: ListBlock = { tag: item.tag, start: item.start, items: [] };
      top.block.items[top.block.items.length - 1]!.children.push(block); open.push({ block, indent: item.indent });
    } else if (top) {
      while (open.length > 1 && item.indent < open[open.length - 1]!.indent) open.pop();
      top = open[open.length - 1]!;
      if (item.indent > top.indent) {
        const block: ListBlock = { tag: item.tag, start: item.start, items: [] };
        top.block.items[top.block.items.length - 1]!.children.push(block); open.push({ block, indent: item.indent });
      } else if (top.block.tag !== item.tag) {
        open.pop();
        const block: ListBlock = { tag: item.tag, start: item.start, items: [] }; const parent = open[open.length - 1];
        if (parent) parent.block.items[parent.block.items.length - 1]!.children.push(block); else roots.push(block);
        open.push({ block, indent: item.indent });
      }
    } else {
      const block: ListBlock = { tag: item.tag, start: item.start, items: [] }; roots.push(block); open.push({ block, indent: item.indent });
    }
    top = open[open.length - 1]!;
    top.block.items.push({ checked: item.checked, content: renderInline(item.content, `${key}-in-${itemKey++}`, ctx), children: [] });
  };
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) { flushPara(); continue; }
    const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (heading) { flushPara(); flushLists(); const Tag = heading[1]!.length === 1 ? "h2" : heading[1]!.length === 2 ? "h3" : "h4"; output.push(<Tag key={`${key}-h-${output.length}`} className="md-h">{renderInline(heading[2]!, `${key}-hi-${output.length}`, ctx)}</Tag>); continue; }
    const item = parseItem(line);
    if (item) { flushPara(); pushItem(item); continue; }
    flushLists(); para.push(line);
  }
  flushPara(); flushLists(); return output;
}

function renderList(block: ListBlock, key: string): ReactNode {
  const items = block.items.map((item, index) => {
    const subLists = item.children.map((child, childIndex) => renderList(child, `${key}-n-${index}-${childIndex}`));
    // A task row is a flex container; wrap its body so a nested list flows
    // below the text instead of becoming another column.
    const body = <>{item.content}{subLists}</>;
    return (
      <li key={`${key}-i-${index}`} className={item.checked === undefined ? undefined : "md-task-item"}>
        {item.checked !== undefined && <span className={`md-check${item.checked.toLowerCase() === "x" ? " checked" : ""}`} aria-hidden="true">{item.checked.toLowerCase() === "x" ? <Icon name="check" size={10} /> : null}</span>}
        {item.checked !== undefined && subLists.length ? <div>{body}</div> : body}
      </li>
    );
  });
  return block.tag === "ol"
    ? <ol key={key} className="md-list" start={block.start === 1 ? undefined : block.start}>{items}</ol>
    : <ul key={key} className="md-list">{items}</ul>;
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
