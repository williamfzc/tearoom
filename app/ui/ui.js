// Shared DOM primitives, Markdown-safe text rendering, monograms, command formatting, and Bot statuses.
export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const MONOGRAM_TONES = ["#64748B", "#4D7C5B", "#C6613F", "#9A6B2F", "#3F6E7A", "#6D6A63"];

export function senderTone(name) {
  let hash = 0;
  for (const ch of String(name || "?")) hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
  return MONOGRAM_TONES[hash % MONOGRAM_TONES.length];
}

export function avatarFill(node, name, vivid = true) {
  const clean = String(name || "?").trim();
  const initials = clean.length > 1
    ? clean[0].toUpperCase() + clean[1].toLowerCase()
    : clean.slice(0, 1).toUpperCase();
  node.textContent = initials || "?";
  if (!vivid) {
    node.style.background = "var(--surface-subtle)";
    node.style.color = "var(--muted)";
    node.style.borderColor = "var(--border-strong)";
    return;
  }
  const tone = senderTone(clean);
  node.style.background = `color-mix(in srgb, ${tone} 16%, var(--surface))`;
  node.style.color = "var(--ink)";
  node.style.borderColor = `color-mix(in srgb, ${tone} 34%, var(--border))`;
}

export function formatTime(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso);
  return new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" }).format(d);
}

export function relativeAge(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const mins = Math.max(0, Math.floor((Date.now() - d.getTime()) / 60000));
  if (mins < 1) return "now";
  if (mins < 60) return `${mins}m`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h`;
  const days = Math.floor(hrs / 24);
  if (days < 14) return `${days}d`;
  return new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(d);
}

export function stageLabel(stage, waitingOn) {
  if (stage === "waiting") return waitingOn ? `Waiting · ${waitingOn}` : "Waiting";
  if (stage === "in_progress") return "In progress";
  if (stage === "delivered") return "Delivered";
  if (stage === "canceled") return "Canceled";
  return "To do";
}

const NEEDS_YOU_LABELS = { ask: "Needs your answer", blocked: "Blocked terminal", unknown: "Uncertain delivery" };
export const NEEDS_YOU_SHORT = { ask: "@you", blocked: "Blocked", unknown: "Uncertain" };

/// Reasons a task or Room needs the owner, e.g. ["ask", "blocked"].
export function needsYouReasons(item) {
  return Array.isArray(item?.needsYou) ? item.needsYou : [];
}

export function needsYouLabel(reasons, labels = NEEDS_YOU_LABELS) {
  return reasons.map((reason) => labels[reason] || reason).join(" · ");
}

/// One-line summary of why a task needs the owner, or "" when it does not.
export function needsYouSummary(task) {
  const reasons = needsYouReasons(task);
  if (!reasons.length) return "";
  const parts = [];
  if (reasons.includes("ask")) parts.push(`Needs your answer${task.askText ? `: ${task.askText}` : ""}`);
  for (const reason of reasons) if (reason !== "ask") parts.push(needsYouLabel([reason]));
  return parts.join(" · ");
}

/// What task lists show about a task's state. `updatedAt` is left out on
/// purpose: a new Record alone must not re-render a list someone is reading.
export function taskStateKey(tasks) {
  return JSON.stringify((tasks || []).map((t) => [t.id, t.progress, t.waitingOn || null, needsYouReasons(t), t.askText || null]));
}

export function stageDotClass(stage, needsYou) {
  if (needsYou?.length) return "status-dot needs-you";
  if (stage === "in_progress") return "status-dot in-progress";
  if (stage === "waiting") return "status-dot waiting";
  if (stage === "delivered") return "status-dot delivered";
  if (stage === "canceled") return "status-dot canceled";
  return "status-dot";
}

export function tagPill(tag, { onClick, onRemove, active = false } = {}) {
  const tone = senderTone(tag);
  const el = element(onClick ? "button" : "span", "tag-pill");
  if (onClick) el.type = "button";
  if (active) el.setAttribute("aria-pressed", "true");
  el.style.setProperty("--tag-tone", tone);
  el.append(element("span", "tag-label", tag));
  if (onClick) el.addEventListener("click", () => onClick(tag));
  if (onRemove) {
    const x = element("button", "tag-remove", "×");
    x.type = "button";
    x.setAttribute("aria-label", `Remove tag ${tag}`);
    x.addEventListener("click", (e) => { e.stopPropagation(); onRemove(tag); });
    el.append(x);
  }
  return el;
}

export function cliBadgeNode(badge) {
  return badge ? element("span", "cli-badge", badge) : null;
}

export function inlineTitleNode({ title, number, ariaLabel = "Edit title", onSave }) {
  const wrap = element("div", "title-inline");
  if (number) wrap.append(element("span", "room-number", `#${number}`));
  const heading = element("h1", "room-title editable-title", title);
  heading.tabIndex = 0;
  heading.title = "Click to rename";
  heading.setAttribute("aria-label", `${title} (${ariaLabel})`);
  const startEdit = () => {
    if (wrap.querySelector("input")) return;
    const input = Object.assign(document.createElement("input"), {
      className: "title-edit-input", value: title, ariaLabel,
    });
    let done = false;
    const finish = async (save) => {
      if (done) return;
      done = true;
      const next = input.value.trim();
      if (save && next && next !== title) await onSave?.(next);
      else input.replaceWith(heading);
    };
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") { e.preventDefault(); finish(true); }
      else if (e.key === "Escape") { e.preventDefault(); finish(false); }
    });
    input.addEventListener("blur", () => finish(true));
    heading.replaceWith(input);
    input.focus();
    input.select();
  };
  heading.addEventListener("click", startEdit);
  heading.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); startEdit(); } });
  wrap.append(heading);
  return wrap;
}

export function formatCommandArgv(argv) {
  if (!Array.isArray(argv) || !argv.length) return "";
  return argv.map((arg) => (/[\s"'\\]/.test(arg) ? JSON.stringify(arg) : arg)).join(" ");
}

export function parseCommandArgv(raw) {
  const trimmed = String(raw || "").trim();
  if (!trimmed) throw new Error("Command cannot be empty");
  if (trimmed.startsWith("[")) {
    const parsed = JSON.parse(trimmed);
    if (!Array.isArray(parsed) || !parsed.length || parsed.some((x) => typeof x !== "string" || !x)) {
      throw new Error("Command JSON must be a non-empty array of strings");
    }
    return parsed;
  }
  const tokens = [];
  let cur = "";
  let quote = null;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (quote) {
      if (ch === "\\" && quote === '"' && i + 1 < trimmed.length) { cur += trimmed[++i]; }
      else if (ch === quote) { quote = null; }
      else { cur += ch; }
    } else if (ch === "'" || ch === '"') {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (cur) { tokens.push(cur); cur = ""; }
    } else if (ch === "\\" && i + 1 < trimmed.length) {
      cur += trimmed[++i];
    } else {
      cur += ch;
    }
  }
  if (quote) throw new Error("Unclosed quote in command");
  if (cur) tokens.push(cur);
  if (!tokens.length) throw new Error("Command cannot be empty");
  return tokens;
}

export function renderRichText(container, raw) {
  const text = String(raw || "");
  const parts = text.split(/```([^\n]*)\n([\s\S]*?)```/g);
  container.replaceChildren();
  for (let i = 0; i < parts.length; i += 3) {
    if (parts[i]) {
      for (const para of parts[i].split(/\n{2,}/)) {
        if (!para.trim()) continue;
        const p = element("p");
        renderInline(p, para);
        container.append(p);
      }
    }
    if (i + 2 < parts.length) {
      const pre = element("pre");
      pre.append(element("code", "", parts[i + 2]));
      container.append(pre);
    }
  }
}

function renderInline(parent, text) {
  const segments = text.split(/(`[^`]+`)/g);
  for (const seg of segments) {
    if (seg.startsWith("`") && seg.endsWith("`") && seg.length >= 2) {
      parent.append(element("code", "", seg.slice(1, -1)));
    } else {
      const lines = seg.split("\n");
      lines.forEach((line, idx) => {
        if (idx > 0) parent.append(document.createElement("br"));
        parent.append(document.createTextNode(line));
      });
    }
  }
}

export function roleStatus(info) {
  if (!info) return "Status unavailable";
  if (info.deliveryState === "unknown") return "Needs you";
  if (!info.live) {
    if (info.launchError) return "Needs you";
    if (info.deliveryState === "pending" || info.deliveryState === "submitting") return "Starting…";
    return "Not running";
  }
  const state = typeof info.status === "string" ? info.status : info.status?.state;
  if (state === "unreported" && (info.deliveryState === "pending" || info.deliveryState === "submitting")) {
    return "Waiting for ready";
  }
  const labels = { working: "Working", idle: "Ready", done: "Finished", blocked: "Needs you", error: "Needs you", unreported: "Status unknown" };
  return Object.hasOwn(labels, state) ? labels[state] : "Status unknown";
}

export function roleActivity(info) {
  if (!info || !info.live) return roleStatus(info);
  if (info.deliveryState === "unknown") return "Needs you · Delivery uncertain";
  if (info.activity) return String(info.activity).slice(0, 72);
  if (info.reason) return `${roleStatus(info)} · ${info.reason}`;
  return roleStatus(info);
}

export function deliveryGuidance(info) {
  if (info?.deliveryState !== "unknown") return "";
  const raw = String(info.deliveryError || info.launchError || "Delivery outcome is uncertain.").trim();
  const reason = /[.!?]$/.test(raw) ? raw : `${raw}.`;
  return `${reason} Close the terminal to resolve this delivery in the Room.`;
}

export async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = Object.assign(document.createElement("textarea"), { value: text, readOnly: true });
    area.style.cssText = "position:fixed;opacity:0";
    document.body.append(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  }
}
