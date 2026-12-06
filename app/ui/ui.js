// Shared Format-6 DOM, Needs-you naming, command, Markdown, and clipboard primitives.
export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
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

export function renderRichText(container, raw) {
  const text = String(raw || "");
  const parts = text.split(/```([^\n]*)\n([\s\S]*?)```/g);
  container.replaceChildren();
  for (let i = 0; i < parts.length; i += 3) {
    if (parts[i]) for (const para of parts[i].split(/\n{2,}/)) {
      if (!para.trim()) continue;
      const p = element("p"); renderInline(p, para); container.append(p);
    }
    if (i + 2 < parts.length) container.append(element("pre", "", parts[i + 2]));
  }
}

function renderInline(parent, text) {
  for (const segment of text.split(/(`[^`]+`)/g)) {
    if (segment.startsWith("`") && segment.endsWith("`")) parent.append(element("code", "", segment.slice(1, -1)));
    else segment.split("\n").forEach((line, index) => { if (index) parent.append(document.createElement("br")); parent.append(document.createTextNode(line)); });
  }
}

export async function copyText(text) {
  try { await navigator.clipboard.writeText(text); }
  catch {
    const area = Object.assign(document.createElement("textarea"), { value: text, readOnly: true });
    area.style.cssText = "position:fixed;opacity:0"; document.body.append(area); area.select(); document.execCommand("copy"); area.remove();
  }
}
