// Shared Format-6 DOM, icons, Needs-you naming, command, Markdown, and clipboard primitives.
export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

// A small consistent line-icon set: 24px grid, 1.8px strokes, currentColor.
export function icon(name, size = 16) {
  const shapes = {
    search: [["circle", { cx: 11, cy: 11, r: 7 }], ["path", { d: "M16.5 16.5 21 21" }]],
    folder: [["path", { d: "M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2h7.5A2.5 2.5 0 0 1 21 9.5v8A2.5 2.5 0 0 1 18.5 20h-13A2.5 2.5 0 0 1 3 17.5z" }]],
    list: [["path", { d: "M8 6h13M8 12h13M8 18h13" }], ["path", { d: "M3.5 6h.01M3.5 12h.01M3.5 18h.01" }]],
    chevron: [["path", { d: "m9 6 6 6-6 6" }]],
    file: [["path", { d: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" }], ["path", { d: "M14 3v5h5" }]],
    plus: [["path", { d: "M12 5v14M5 12h14" }]],
    message: [["path", { d: "M21 15a2 2 0 0 1-2 2H8l-5 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" }]],
    terminal: [["path", { d: "m4 17 5-5-5-5" }], ["path", { d: "M12 19h8" }]],
    person: [["circle", { cx: 12, cy: 8, r: 4 }], ["path", { d: "M4 21a8 8 0 0 1 16 0" }]],
    alert: [["circle", { cx: 12, cy: 12, r: 9 }], ["path", { d: "M12 8v5M12 16h.01" }]],
    more: [["circle", { cx: 5, cy: 12, r: 1.5 }], ["circle", { cx: 12, cy: 12, r: 1.5 }], ["circle", { cx: 19, cy: 12, r: 1.5 }]],
    check: [["path", { d: "M5 13l4 4L19 7" }]],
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

// An inspector disclosure whose summary carries the noun and its count.
export function fold(title, count, open = false) {
  const details = element("details", "inspector-fold");
  details.open = open;
  details.append(element("summary", "", `${title}${count ? ` ${count}` : ""}`));
  return details;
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

export async function copyText(text) {
  try { await navigator.clipboard.writeText(text); }
  catch {
    const area = Object.assign(document.createElement("textarea"), { value: text, readOnly: true });
    area.style.cssText = "position:fixed;opacity:0"; document.body.append(area); area.select(); document.execCommand("copy"); area.remove();
  }
}
