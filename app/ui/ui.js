// Shared DOM primitives, Markdown-safe text rendering, avatars, and observed Bot status labels.
export function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export function senderHue(name) {
  let hash = 0;
  for (const ch of String(name || "?")) hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
  return hash % 360;
}

export function avatarFill(node, name, vivid = true) {
  const clean = String(name || "?").trim();
  const hue = senderHue(clean);
  node.textContent = clean.length > 1
    ? clean[0].toUpperCase() + clean[1].toLowerCase()
    : clean.slice(0, 1).toUpperCase();
  node.style.background = `hsl(${hue} ${vivid ? 60 : 28}% ${vivid ? 46 : 40}%)`;
}

export function formatTime(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso);
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function stageLabel(stage, waitingOn) {
  if (stage === "waiting") return waitingOn ? `Waiting · ${waitingOn}` : "Waiting";
  if (stage === "in_progress") return "In progress";
  if (stage === "delivered") return "Delivered";
  return "To do";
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
  const labels = {
    working: "Working",
    idle: "Ready",
    done: "Finished",
    blocked: "Needs you",
    error: "Needs you",
    unreported: "Status unknown",
  };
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
  const reason = String(info.deliveryError || info.launchError || "Delivery outcome is uncertain.").trim();
  return `${reason} Inspect the Room and terminal before resolving.`;
}

export function renderDeliveryGuidance(node, info, context) {
  const text = deliveryGuidance(info);
  if (!text) return false;
  node.hidden = false;
  const copy = element("button", "drawer-copy", "Copy resolve commands");
  copy.type = "button";
  copy.addEventListener("click", async () => {
    const cmd = [
      "tearoom collab deliveries",
      `tearoom collab resolve --room '${context.room}' --seq ${info.deliverySeq} --bot '${context.bot}' --outcome delivered`,
      `# or --outcome skip / --outcome retry --confirm`,
    ].join("\n");
    await copyText(cmd);
    copy.textContent = "Copied";
    setTimeout(() => { if (copy.isConnected) copy.textContent = "Copy resolve commands"; }, 1500);
  });
  node.replaceChildren(element("p", "", text), copy);
  return true;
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
