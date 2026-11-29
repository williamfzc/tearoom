// Tearoom room interface: shared DOM primitives and renderers for the roster,
// the status labels, and the overflow menus. The message stream itself lives
// in message-list.js.

import { transport } from "./transport.js";

export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

// One stable hue per name: room avatars, sender bubble tints, and name
// labels all read from it, so a sender looks the same everywhere.
export function senderHue(name) {
  let hash = 0;
  for (const ch of name) hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
  return hash % 360;
}

// A flat per-name hue for the initial avatar, in the spirit of the contact
// avatars in the native Messages list. No name means neutral gray.
// `vivid` marks a Bot: its hue stays strong where people stay muted, so the
// Bots in a group read apart at a glance.
export function avatarFill(node, name, vivid = false) {
  const clean = String(name || "?").trim();
  const hue = senderHue(name || "?");
  node.textContent = vivid && clean.length > 1
    ? clean[0].toUpperCase() + clean[1].toLowerCase()
    : clean.slice(0, 1).toUpperCase();
  node.style.background = name
    ? `hsl(${hue} ${vivid ? 62 : 28}% ${vivid ? 48 : 40}%)`
    : "#8e8e93";
  node.classList.toggle("vivid", Boolean(vivid && name));
}

export function renderRoster(node, room, onRole) {
  const roles = Array.isArray(room?.roles) ? room.roles : [];
  if (!roles.length) { node.textContent = ""; node.hidden = true; return; }
  node.hidden = false;
  const list = element("div", "roster-list");
  node.replaceChildren(list);
  roles.forEach((role) => {
    const card = element(onRole ? "button" : "span", onRole ? "roster-card" : "roster-card static");
    const avatar = element("span", "avatar role-avatar");
    avatarFill(avatar, role, true);
    avatar.setAttribute("aria-hidden", "true");
    const detail = element("span", "role-detail");
    detail.append(element("span", "role-name", role));
    if (onRole) {
      Object.assign(card, { type: "button", title: role });
      card.setAttribute("aria-label", `Open @${role}'s terminal. Checking status.`);
      card.addEventListener("click", () => onRole(role));
      const status = element("span", "role-status", "Checking…");
      status.dataset.role = role;
      detail.append(status);
    }
    card.append(avatar, detail);
    list.append(card);
  });
}
// The short state words under a Bot's name. "Finished" describes the Agent's
// turn, not task delivery; a live panel that reported nothing yet is unknown,
// never Working.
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
const activityReasons = { question: "Needs your reply", permission: "Needs approval", auth: "Needs sign-in" };
function shortActivity(value) {
  const text = String(value).replace(/\s+/g, " ").trim();
  return text.length > 72 ? `${text.slice(0, 69)}…` : text;
}
const shellQuote = (value) => `'${String(value).replaceAll("'", `'\\''`)}'`;
function deliveryResolveCommands({ root, room, role, catalog }, seq) {
  const at = (line) => catalog
    ? `TEAROOM_TASK_HOME=${shellQuote(root)} tearoom --task-list ${line}`
    : `cd ${shellQuote(root)} && tearoom ${line}`;
  const resolve = at(`collab resolve --room ${shellQuote(room)} --seq ${seq} --role ${shellQuote(role)} --outcome`);
  return [
    "# Inspect uncertain deliveries for this workspace:",
    at("collab deliveries"),
    "# After checking the Room and terminal, resolve the outcome:",
    `# ${resolve} delivered`,
    `# ${resolve} skip`,
    `# ${resolve} retry --confirm`,
  ].join("\n");
}
export function deliveryGuidance(info) {
  if (info?.deliveryState !== "unknown") return "";
  const reason = shortActivity(info.deliveryError || info.launchError || "No delivery outcome was recorded.");
  const punctuation = /[.!?]$/.test(reason) ? "" : ".";
  return `Delivery outcome is uncertain. ${reason}${punctuation} Inspect the Room and terminal before resolving. Tearoom will not retry automatically.`;
}
export function renderDeliveryGuidance(node, info, context) {
  const text = deliveryGuidance(info);
  if (!text) return false;
  const guidance = `${info.deliverySeq}:${text}`;
  if (node.dataset.guidance === guidance && !node.hidden) return true;
  node.dataset.guidance = guidance;
  node.hidden = false;
  const copy = element("button", "drawer-copy", "Copy resolve commands");
  copy.type = "button";
  copy.addEventListener("click", async () => {
    const commands = deliveryResolveCommands(context, info.deliverySeq);
    try {
      await navigator.clipboard.writeText(commands);
    } catch {
      const area = Object.assign(document.createElement("textarea"), { value: commands, readOnly: true });
      area.style.cssText = "position:fixed;opacity:0";
      document.body.append(area);
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    copy.textContent = "Copied";
    setTimeout(() => { if (copy.isConnected) copy.textContent = "Copy resolve commands"; }, 1500);
  });
  node.replaceChildren(element("p", "", text), copy);
  return true;
}
// Only hc's explicit message/reason is activity; PTY text and titles are not.
export function roleActivity(info) {
  if (!info || !info.live) return roleStatus(info);
  if (info.deliveryState === "unknown") return "Needs you · Delivery uncertain";
  const explicit = shortActivity(info.activity || info.message || "");
  if (explicit) return explicit;
  const reason = activityReasons[info.reason || info.kind];
  if (reason) return reason;
  const progress = Number.isInteger(info.progress) && info.progress >= 0 && info.progress <= 100 ? ` · ${info.progress}%` : "";
  return `${roleStatus(info)}${progress}`;
}
const checkingStatus = new WeakSet();
// The hc report carries no clock, so the strip times Working from the
// transition it observes. Until one is seen, no duration shows: a count
// invented from an unknown start would lie.
const workingSince = new WeakMap();
function elapsedLabel(since, at) {
  const total = Math.max(0, Math.round((at - since) / 1000));
  const minutes = Math.floor(total / 60);
  return total < 60 ? `${total}s` : minutes < 60 ? `${minutes}m` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}
// Refreshes every role pill in the strip and, once a full round of lookups
// settles, reports each role's observed state to `onStates` (a Map).
export function refreshRoster(node, { root, id }, isCurrent, onStates = null) {
  const statuses = [...node.querySelectorAll(".role-status")];
  const observe = async (status) => {
    if (checkingStatus.has(status)) return null;
    checkingStatus.add(status);
    const info = await transport.panelInfo({ root, room: id, role: status.dataset.role }).catch(() => null);
    checkingStatus.delete(status);
    if (!status.isConnected || !isCurrent()) return null;
    const state = info
      ? (info.live
        ? (typeof info.status === "string" ? info.status : info.status?.state)
        : (info.deliveryState === "unknown" || info.launchError ? "blocked"
          : (info.deliveryState === "pending" || info.deliveryState === "submitting" ? "starting" : "missing")))
      : "unavailable";
    const watch = workingSince.get(status);
    // The count starts only at an observed return to Working; joining
    // mid-work shows no invented start time.
    if (!watch) workingSince.set(status, { state, since: undefined });
    else if (state !== watch.state) {
      watch.state = state;
      watch.since = state === "working" ? Date.now() : undefined;
    }
    const since = state === "working" ? workingSince.get(status)?.since : undefined;
    const label = since ? `${roleActivity(info)} · ${elapsedLabel(since, Date.now())}` : roleActivity(info);
    if (status.textContent !== label) {
      status.textContent = label;
      status.closest("button").setAttribute("aria-label", `Open @${status.dataset.role}'s terminal. ${label}.`);
    }
    status.dataset.state = state;
    status.toggleAttribute("data-uncertain", info?.deliveryState === "unknown");
    return [status.dataset.role, state];
  };
  Promise.all(statuses.map(observe)).then((entries) => {
    const settled = entries.filter(Boolean);
    if (settled.length === statuses.length && isCurrent()) onStates?.(new Map(settled));
  });
}

// The <details> overflow menus close on a choice, on Escape (refocusing the
// trigger), and outside clicks. A trigger whose menu lost its last enabled
// item hides itself: the phone's Room menu carries neither progress nor
// delete, and a dangling ⋯ with an empty menu is a dead control.
export function initMenus() {
  const sync = (menu) => {
    const summary = menu.querySelector("summary");
    if (!summary) return;
    const usable = [...menu.querySelectorAll(".overflow-items button")].some((item) => !item.hidden);
    // setAttribute fires observers even for an identical value; write on change only.
    if (summary.hidden !== !usable) summary.hidden = !usable;
  };
  for (const menu of document.querySelectorAll("details.overflow")) {
    sync(menu);
    new MutationObserver(() => sync(menu))
      .observe(menu, { childList: true, subtree: true, attributeFilter: ["hidden"] });
  }
  document.addEventListener("click", (event) => {
    const { target } = event;
    for (const menu of document.querySelectorAll("details.overflow")) {
      if (menu.open && (!menu.contains(target) || (!event.keepMenu && target.closest("button")))) menu.open = false;
    }
  });
  document.addEventListener("keydown", ({ key, target }) => {
    const menu = target?.closest?.("details.overflow");
    if (key === "Escape" && menu?.open) {
      menu.open = false;
      menu.querySelector("summary").focus();
    }
  });
}

export function timeLabel(at) {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? "" : date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

// Rail rows age better with coarse labels than with clock times: a row that
// said 14:02 yesterday should not still say 14:02.
export function ageLabel(at) {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return "";
  const seconds = Math.max(0, (Date.now() - date.getTime()) / 1000);
  if (seconds < 60) return "now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  if (days < 7) return `${days}d`;
  return date.toLocaleDateString([], { month: "short", day: "numeric" });
}
