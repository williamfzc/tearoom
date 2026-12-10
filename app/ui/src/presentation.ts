// Pure desktop formatters and the clipboard boundary shared by renderer views.
// Formatters never read IPC state; callers pass timestamps and command argv.
export async function copyText(text: unknown) {
  const value = String(text || "");
  if (!value) throw new Error("There is no CLI recipe to copy");
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(value);
    return;
  }
  const input = document.createElement("textarea");
  input.className = "clipboard-fallback";
  input.value = value;
  input.setAttribute("readonly", "");
  input.style.position = "fixed";
  input.style.opacity = "0";
  document.body.append(input);
  input.select();
  try {
    if (!document.execCommand("copy")) throw new Error("Clipboard access is unavailable");
  } finally { input.remove(); }
}

export function initials(name: string | null | undefined) {
  return String(name || "?").trim().split(/\s+/).map((part) => part[0]).join("").slice(0, 2).toUpperCase();
}

// Product names for live Needs-you reasons, shared by the board badge and the
// Task peek banner; unknown reason codes pass through verbatim.
const needsYouLabels: Record<string, string> = { ask: "Needs your answer", blocked: "Blocked terminal", attention: "Runtime attention" };

export function needsYouLabel(reason: string) {
  return needsYouLabels[reason] || reason;
}

// Product names for Task statuses, shared by the Status dropdown and the board
// group titles; `reopened` is the transition back out of a closed status.
export const taskStatusLabels: Record<string, string> = {
  todo: "To do", in_progress: "In progress", waiting: "Waiting",
  delivered: "Delivered", canceled: "Canceled", reopened: "Reopen",
};

export function formatRelativeTime(iso?: string | null) {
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

export function formatClockTime(iso?: string | null) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export function formatDayLabel(iso?: string | null) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const now = new Date();
  const key = (dt: Date) => `${dt.getFullYear()}-${dt.getMonth()}-${dt.getDate()}`;
  if (key(d) === key(now)) return "Today";
  const yest = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (key(d) === key(yest)) return "Yesterday";
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

export function formatFullTime(iso?: string | null) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso);
  return d.toLocaleString();
}

export function formatDuration(startedMs?: number | null, finishedMs?: number | null) {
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

export function formatCommandArgv(argv?: string[] | null) {
  if (!Array.isArray(argv) || !argv.length) return "";
  if (argv.some((arg) => !arg || /[\x00-\x1f\x7f]/.test(arg))) return JSON.stringify(argv);
  return argv.map((arg) => (/[^\w@%+=:,./-]/.test(arg) ? JSON.stringify(arg) : arg)).join(" ");
}

export function parseCommandArgv(raw: string) {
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
  let quote: string | null = null;
  let started = false;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed.charAt(i);
    if (!quote && /\s/.test(ch)) {
      if (started) tokens.push(current);
      current = "";
      started = false;
      continue;
    }
    started = true;
    if (quote) {
      if (ch === "\\" && quote === '"' && i + 1 < trimmed.length) current += trimmed.charAt(++i);
      else if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === "'" || ch === '"') quote = ch;
    else if (ch === "\\" && i + 1 < trimmed.length) current += trimmed.charAt(++i);
    else current += ch;
  }
  if (quote) throw new Error("Unclosed quote in command");
  if (started) tokens.push(current);
  if (!tokens[0]) throw new Error("Command cannot be empty");
  return tokens;
}

export function agentDisplayName(command: unknown) {
  const bin = Array.isArray(command) ? command[0] : typeof command === "string" ? command.trim().split(/\s+/)[0] : "";
  const base = String(bin || "").split(/[\\/]/).pop()?.replace(/\.exe$/i, "");
  if (!base) return "";
  return base === "pi-real" ? "pi" : base;
}

function formatInterval(seconds?: number): string {
  if (!seconds) return "0s";
  if (seconds % 3600 === 0) return `${seconds / 3600}h`;
  if (seconds % 60 === 0) return `${seconds / 60}m`;
  return `${seconds}s`;
}

export function wakeScheduleLabel(schedule?: { kind: string; cron?: string; tz?: string; seconds?: number; at?: string } | null): string {
  if (!schedule) return "wait";
  if (schedule.kind === "cron") return schedule.tz ? `cron ${schedule.cron} (${schedule.tz})` : `cron ${schedule.cron}`;
  if (schedule.kind === "every") return `every ${formatInterval(schedule.seconds)}`;
  if (schedule.kind === "in") return `in ${formatInterval(schedule.seconds)}`;
  if (schedule.kind === "at") return schedule.at ? `at ${new Date(schedule.at).toLocaleString()}` : "at";
  if (schedule.kind === "now") return "now";
  return "command wait";
}

export function wakeNextRunLabel(nextRun?: string | null): string {
  if (!nextRun) return "";
  const timestamp = Date.parse(nextRun);
  if (Number.isNaN(timestamp)) return `next ${nextRun}`;
  const seconds = Math.max(0, Math.round((timestamp - Date.now()) / 1000));
  if (seconds < 60) return `next in ${seconds}s`;
  if (seconds < 3600) return `next in ${Math.ceil(seconds / 60)}m`;
  if (seconds < 86400) return `next in ${Math.ceil(seconds / 3600)}h`;
  return `next ${new Date(timestamp).toLocaleString()}`;
}
