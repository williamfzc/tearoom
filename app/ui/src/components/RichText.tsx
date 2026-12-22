/**
 * Safe React renderer for Markdown and GFM used in Record text.
 * Links are restricted to HTTP(S) and workspace #N Task references.
 */
import { Children, Fragment, isValidElement, type ReactNode } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import type { TaskSummary } from "../ipc/types";
import { taskStatusLabels } from "../presentation";
import { transport } from "../ipc/transport";
import { Icon } from "./Icon";

export interface TaskLinkProps {
  tasks?: TaskSummary[];
  onTask?: (id: string) => void;
}

const HTTP_URL = /^https?:\/\//i;

function safeUrlTransform(url: string): string {
  return HTTP_URL.test(url) ? url : "";
}

function matchTaskLink(before: string, num: string, { tasks, onTask }: TaskLinkProps): ReactNode | null {
  if (!tasks?.length || !onTask) return null;
  if (before && !/[\s([{"'，。；：、（【“‘\p{Script=Han}]$/u.test(before)) return null;
  if (/(?:^|\b)(?:pr|commit|step|line)\**[^\S\n]*$/i.test(before)) return null;
  const task = tasks.find((item) => String(item.number) === num);
  if (!task) return null;
  return (
    <button
      type="button"
      className="task-link"
      data-task-id={task.id}
      title={`#${task.number} ${task.title} · ${taskStatusLabels[task.status] || task.status}`}
      onClick={() => onTask(task.id)}
    >
      #{num}
    </button>
  );
}

function linkifyText(text: string, ctx: TaskLinkProps, keyPrefix: string, preceding: string): ReactNode {
  if (!ctx.tasks?.length || !ctx.onTask || !text.includes("#")) return text;
  const output: ReactNode[] = [];
  let last = 0;
  let idx = 0;
  for (const match of text.matchAll(/#\d+\b/g)) {
    const start = match.index!;
    const raw = match[0]!;
    const link = matchTaskLink(preceding + text.slice(0, start), raw.slice(1), ctx);
    if (!link) continue;
    if (start > last) output.push(text.slice(last, start));
    output.push(<Fragment key={`${keyPrefix}-${idx++}`}>{link}</Fragment>);
    last = start + raw.length;
  }
  if (!output.length) return text;
  if (last < text.length) output.push(text.slice(last));
  return output;
}

function withTaskLinks(children: ReactNode, ctx: TaskLinkProps): ReactNode {
  if (!ctx.tasks?.length || !ctx.onTask) return children;
  // Markdown splits a formatted prefix such as **PR** from the following number.
  let preceding = "";
  return Children.map(children, (child, index) => {
    const result = typeof child === "string" ? linkifyText(child, ctx, `tl-${index}`, preceding) : child;
    const value = isValidElement<{ children?: ReactNode }>(child) ? child.props.children : child;
    preceding = typeof value === "string" ? value : "";
    return result;
  });
}

function TaskCheck({ checked }: { checked: boolean }) {
  return (
    <span className={`md-check${checked ? " checked" : ""}`} aria-hidden="true">
      {checked ? <Icon name="check" size={10} /> : null}
    </span>
  );
}

function buildComponents(ctx: TaskLinkProps): Components {
  return {
    h1: ({ children }) => <h1 className="md-h">{withTaskLinks(children, ctx)}</h1>,
    h2: ({ children }) => <h2 className="md-h">{withTaskLinks(children, ctx)}</h2>,
    h3: ({ children }) => <h3 className="md-h">{withTaskLinks(children, ctx)}</h3>,
    h4: ({ children }) => <h4 className="md-h">{withTaskLinks(children, ctx)}</h4>,
    h5: ({ children }) => <h5 className="md-h">{withTaskLinks(children, ctx)}</h5>,
    h6: ({ children }) => <h6 className="md-h">{withTaskLinks(children, ctx)}</h6>,
    p: ({ children }) => <p>{withTaskLinks(children, ctx)}</p>,
    blockquote: ({ children }) => <blockquote className="md-blockquote">{withTaskLinks(children, ctx)}</blockquote>,
    hr: () => <hr className="md-hr" />,
    del: ({ children }) => <del className="md-del">{withTaskLinks(children, ctx)}</del>,
    strong: ({ children }) => <strong>{withTaskLinks(children, ctx)}</strong>,
    em: ({ children }) => <em>{withTaskLinks(children, ctx)}</em>,
    ul: ({ children }) => <ul className="md-list">{children}</ul>,
    ol: ({ children, start }) => <ol className="md-list" start={start}>{children}</ol>,
    li: ({ className, children, node }) => {
      const isTask = typeof className === "string" && className.split(/\s+/).includes("task-list-item");
      if (!isTask) return <li>{withTaskLinks(children, ctx)}</li>;
      const parts = Children.toArray(children);
      const inputIndex = parts.findIndex((child) => isValidElement<{ type?: string }>(child) && child.props.type === "checkbox");
      const input = inputIndex >= 0 ? parts[inputIndex] : null;
      const checked = isValidElement<{ checked?: boolean }>(input) && Boolean(input.props.checked);
      const rest = inputIndex >= 0 ? parts.slice(inputIndex + 1) : parts;
      const normalized = rest.map((part, idx) => (idx === 0 && typeof part === "string" ? part.replace(/^ /, "") : part));
      const hasSubList = Boolean(node?.children.some((c) => c.type === "element" && (c.tagName === "ul" || c.tagName === "ol")));
      const body = withTaskLinks(normalized, ctx);
      return (
        <li className="md-task-item">
          <TaskCheck checked={checked} />
          {hasSubList ? <div>{body}</div> : body}
        </li>
      );
    },
    input: ({ type, checked }) => (type === "checkbox" ? <TaskCheck checked={Boolean(checked)} /> : null),
    table: ({ children }) => <div className="md-table-wrap"><table className="md-table">{children}</table></div>,
    th: ({ children }) => <th>{withTaskLinks(children, ctx)}</th>,
    td: ({ children }) => <td>{withTaskLinks(children, ctx)}</td>,
    a: ({ href, children }) => (
      href && HTTP_URL.test(href)
        ? <a href={href} target="_blank" rel="noopener noreferrer" onClick={transport.capabilities.runtimeKind === "mcp" ? (event) => { event.preventDefault(); void transport.openExternal(href); } : undefined}>{children}</a>
        : <>{children}</>
    ),
  };
}

export function RichText({ text, className, ...links }: TaskLinkProps & { text: string; className?: string }) {
  return (
    <div className={className}>
      <Markdown remarkPlugins={[remarkGfm]} urlTransform={safeUrlTransform} components={buildComponents(links)}>
        {text}
      </Markdown>
    </div>
  );
}
