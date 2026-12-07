// Shared Format-6 DOM, icons, Needs-you naming, command, Markdown, and clipboard primitives.
export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export async function copyText(text) {
  const value = String(text || "");
  if (!value) throw new Error("There is no CLI recipe to copy");
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(value);
    return;
  }
  const input = element("textarea", "clipboard-fallback", value);
  input.setAttribute("readonly", "");
  input.style.position = "fixed";
  input.style.opacity = "0";
  document.body.append(input);
  input.select();
  if (!document.execCommand("copy")) throw new Error("Clipboard access is unavailable");
  input.remove();
}

// A small consistent line-icon set: 24px grid, 1.8px strokes, currentColor.
export function icon(name, size = 16) {
  const shapes = {
    settings: [["path", { d: "M4 7h8m4 0h4M4 17h4m4 0h8" }], ["circle", { cx: 14, cy: 7, r: 2 }], ["circle", { cx: 10, cy: 17, r: 2 }]],
    chevron: [["path", { d: "m9 6 6 6-6 6" }]],
    alert: [["circle", { cx: 12, cy: 12, r: 9 }], ["path", { d: "M12 8v5M12 16h.01" }]],
    more: [["circle", { cx: 5, cy: 12, r: 1.5 }], ["circle", { cx: 12, cy: 12, r: 1.5 }], ["circle", { cx: 19, cy: 12, r: 1.5 }]],
    progress: [["path", { d: "M12 3a9 9 0 1 1-6.36 2.64" }]],
    waiting: [["circle", { cx: 12, cy: 12, r: 9 }], ["path", { d: "M8 12h8" }]],
    done: [["circle", { cx: 12, cy: 12, r: 9 }], ["path", { d: "M8.5 12.5l2.2 2.2L15.5 9.8" }]],
  };
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.8");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  for (const [tag, attrs] of shapes[name] || []) {
    const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, String(value));
    svg.append(node);
  }
  return svg;
}

export function initials(name) {
  return String(name || "?").trim().split(/\s+/).map((part) => part[0]).join("").slice(0, 2).toUpperCase();
}

// Product names for live Needs-you reasons, shared by the board badge and the
// Task peek banner; unknown reason codes pass through verbatim.
export function needsYouLabel(reason) {
  return { ask: "Needs your answer", blocked: "Blocked terminal", attention: "Runtime attention" }[reason] || reason;
}

// Product names for Task statuses, shared by the Status dropdown and the board
// group titles; `reopened` is the transition back out of a closed status.
export const taskStatusLabels = {
  todo: "To do", in_progress: "In progress", waiting: "Waiting",
  delivered: "Delivered", canceled: "Canceled", reopened: "Reopen",
};

export function formatRelativeTime(iso) {
  if (!iso) return "";
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "";
  const secs = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (secs < 60) return "Just now";
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  return `${Math.floor(hrs / 24)}d`;
}

export function formatClockTime(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export function formatDayLabel(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const now = new Date();
  const key = (dt) => `${dt.getFullYear()}-${dt.getMonth()}-${dt.getDate()}`;
  if (key(d) === key(now)) return "Today";
  const yest = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (key(d) === key(yest)) return "Yesterday";
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

export function formatFullTime(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso);
  return d.toLocaleString();
}

export function formatDuration(startedMs, finishedMs) {
  if (typeof startedMs !== "number" || Number.isNaN(startedMs)) return "";
  const end = typeof finishedMs === "number" && !Number.isNaN(finishedMs) ? finishedMs : Date.now();
  const total = Math.max(0, Math.floor((end - startedMs) / 1000));
  if (total < 60) return `${total}s`;
  const mins = Math.floor(total / 60);
  const secs = total % 60;
  if (mins < 60) return secs ? `${mins}m ${secs}s` : `${mins}m`;
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return remMins ? `${hrs}h ${remMins}m` : `${hrs}h`;
}

export function formatCommandArgv(argv) {
  if (!Array.isArray(argv) || !argv.length) return "";
  if (argv.some((arg) => !arg || /[\x00-\x1f\x7f]/.test(arg))) return JSON.stringify(argv);
  return argv.map((arg) => (/[^\w@%+=:,./-]/.test(arg) ? JSON.stringify(arg) : arg)).join(" ");
}

export function parseCommandArgv(raw) {
  const trimmed = String(raw || "").trim();
  if (!trimmed) throw new Error("Command cannot be empty");
  if (trimmed.startsWith("[")) {
    const parsed = JSON.parse(trimmed);
    if (!Array.isArray(parsed) || !parsed[0] || parsed.some((x) => typeof x !== "string")) {
      throw new Error("Command JSON must be an array of strings with a program first");
    }
    return parsed;
  }
  const tokens = [];
  let current = "";
  let quote = null;
  let started = false;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (!quote && /\s/.test(ch)) {
      if (started) tokens.push(current);
      current = "";
      started = false;
      continue;
    }
    started = true;
    if (quote) {
      if (ch === "\\" && quote === '"' && i + 1 < trimmed.length) current += trimmed[++i];
      else if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === "'" || ch === '"') quote = ch;
    else if (ch === "\\" && i + 1 < trimmed.length) current += trimmed[++i];
    else current += ch;
  }
  if (quote) throw new Error("Unclosed quote in command");
  if (started) tokens.push(current);
  if (!tokens[0]) throw new Error("Command cannot be empty");
  return tokens;
}

export function agentDisplayName(command) {
  const bin = Array.isArray(command) ? command[0] : typeof command === "string" ? command.trim().split(/\s+/)[0] : "";
  const base = String(bin || "").split(/[\\/]/).pop().replace(/\.exe$/i, "");
  if (!base) return "";
  return base === "pi-real" ? "pi" : base;
}

export function renderRichText(container, raw) {
  const text = String(raw || "");
  const parts = text.split(/```([^\n]*)\n([\s\S]*?)```/g);
  container.replaceChildren();
  for (let i = 0; i < parts.length; i += 3) {
    if (parts[i]) renderBlocks(container, parts[i]);
    if (i + 2 < parts.length) {
      const pre = element("pre");
      pre.append(element("code", "", parts[i + 2]));
      container.append(pre);
    }
  }
}

function renderBlocks(container, text) {
  const lines = text.split("\n");
  let list = null;
  let listTag = "";
  let para = [];
  const flushPara = () => {
    if (!para.length) return;
    const p = element("p");
    renderInline(p, para.join("\n"));
    container.append(p);
    para = [];
  };
  const flushList = () => {
    if (!list) return;
    container.append(list);
    list = null;
    listTag = "";
  };
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) { flushPara(); flushList(); continue; }
    const heading = trimmed.match(/^(#{1,3})\s+(.+)$/);
    if (heading) {
      flushPara(); flushList();
      const tag = heading[1].length === 1 ? "h2" : heading[1].length === 2 ? "h3" : "h4";
      const h = element(tag, "md-h");
      renderInline(h, heading[2]);
      container.append(h);
      continue;
    }
    const ul = line.match(/^\s*[-*]\s+(?:\[([ xX])\]\s+)?(.+)$/);
    if (ul) {
      flushPara();
      if (listTag !== "ul") { flushList(); list = element("ul", "md-list"); listTag = "ul"; }
      const li = element("li");
      if (ul[1] !== undefined) {
        const checked = ul[1].toLowerCase() === "x";
        const box = element("span", `md-check${checked ? " checked" : ""}`, checked ? "✓" : "");
        box.setAttribute("aria-hidden", "true");
        li.className = "md-task-item";
        li.append(box);
      }
      renderInline(li, ul[2]);
      list.append(li);
      continue;
    }
    const ol = line.match(/^\s*\d+\.\s+(.+)$/);
    if (ol) {
      flushPara();
      if (listTag !== "ol") { flushList(); list = element("ol", "md-list"); listTag = "ol"; }
      const li = element("li");
      renderInline(li, ol[1]);
      list.append(li);
      continue;
    }
    flushList();
    para.push(line);
  }
  flushPara();
  flushList();
}

function renderInline(parent, text) {
  const tokenRe = /(`[^`]+`|\*\*[^*\n]+\*\*|\*[^*\n]+\*|\[[^\]\n]+\]\([^)\s\n]+\))/g;
  let last = 0;
  for (const match of text.matchAll(tokenRe)) {
    if (match.index > last) appendLines(parent, text.slice(last, match.index));
    const tok = match[0];
    if (tok.startsWith("`")) parent.append(element("code", "", tok.slice(1, -1)));
    else if (tok.startsWith("**")) parent.append(element("strong", "", tok.slice(2, -2)));
    else if (tok.startsWith("*")) parent.append(element("em", "", tok.slice(1, -1)));
    else {
      const link = tok.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
      if (link && /^https?:\/\//i.test(link[2])) {
        const a = element("a", "", link[1]);
        a.href = link[2];
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        parent.append(a);
      } else {
        appendLines(parent, tok);
      }
    }
    last = match.index + tok.length;
  }
  if (last < text.length) appendLines(parent, text.slice(last));
}

function appendLines(parent, text) {
  text.split("\n").forEach((line, index) => {
    if (index) parent.append(document.createElement("br"));
    parent.append(document.createTextNode(line));
  });
}
