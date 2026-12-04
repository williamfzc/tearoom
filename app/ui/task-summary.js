// Task page header surfaces: why the owner is needed, the one-line current state, and a blocked-terminal banner.
import { element, needsYouLabel, needsYouReasons, stageLabel } from "./ui.js";

const botName = (bots, id) => (bots || []).find((b) => b.id === id)?.name || id;

export function needsYouChip(detail) {
  const reasons = needsYouReasons(detail);
  return reasons.length ? element("span", "needs-you-badge", `Needs you · ${needsYouLabel(reasons)}`) : null;
}

/// One line of current state: stage, what it waits on, the latest handoff, and each Bot's panel.
export function createStateLine(detail, records, bots, onJump) {
  const line = element("div", "state-line");
  const stage = element("span", "", `Stage: ${stageLabel(detail.progress, detail.waitingOn)}`);
  if (detail.progress === "waiting") stage.dataset.stage = "waiting";
  else if (detail.progress === "delivered") stage.dataset.stage = "delivered";
  line.append(stage);
  const handoff = (records || []).findLast((record) => record.author !== "tearoom"
    && record.content?.mentions?.some?.((recipient) => recipient !== "owner"));
  if (handoff) {
    // The handoff is the latest Record actually addressed to a Bot; the recipients shown are that Record's own `mentions`.
    const jump = Object.assign(
      element("button", "reply-jump", `Latest handoff: #${handoff.seq} ${handoff.author === "owner" ? "You" : `@${botName(bots, handoff.author)}`} → ${handoff.content.mentions.filter((recipient) => recipient !== "owner").map((recipient) => `@${botName(bots, recipient)}`).join(", ")}`),
      { type: "button" },
    );
    jump.addEventListener("click", () => onJump?.(handoff.seq));
    line.append(jump);
  }
  const panels = element("span", "state-panels");
  line.append(panels);
  return {
    el: line,
    /// `list` is one `{ name, label }` per roster Bot, from the live panel lookup;
    /// the caller omits Bots whose blocked banner already carries their whole state.
    setPanels(list) {
      panels.replaceChildren(...list.map((p) => {
        const item = element("span", p.label === "Needs you" ? "state-panel needs-you" : "state-panel", `@${p.name} ${p.label}`);
        return item;
      }));
    },
  };
}

/// A Bot paused for a person. The reason is quoted only when the terminal reported one.
export function blockedBanner(member, onOpenTerminal) {
  const banner = element("div", "status-banner");
  const text = element("span", "", member.status === "error"
    ? `@${member.name} reported a terminal error.` : `@${member.name} is blocked in the terminal.`);
  if (member.report) text.append(element("span", "muted", ` Terminal reports: ${member.report}`));
  const open = Object.assign(element("button", "secondary", "Open terminal"), { type: "button" });
  open.addEventListener("click", () => onOpenTerminal?.(member.id));
  banner.append(text, open);
  return banner;
}

/// The Delivered Record, pinned above the stream with the owner's two moves.
export function deliveredSummary(detail, records, bots, { onReopen, onReply, onJump }) {
  const record = (records || []).find((r) => r.seq === detail.deliverySeq);
  if (detail.progress !== "delivered" || !record) return null;
  const box = element("div", "delivery-summary");
  const title = element("div", "delivery-card-title");
  const jump = Object.assign(
    element("button", "reply-jump", `Delivered · #${record.seq} by @${botName(bots, record.author)}`),
    { type: "button" },
  );
  jump.addEventListener("click", () => onJump?.(record.seq));
  title.append(jump);
  const reopen = Object.assign(element("button", "secondary", "↺ Reopen"), { type: "button" });
  reopen.addEventListener("click", () => onReopen?.());
  const reply = Object.assign(element("button", "secondary", `Reply @${botName(bots, record.author)}`), { type: "button" });
  reply.addEventListener("click", () => onReply?.(record.author));
  title.append(reopen, reply);
  const text = typeof record.content === "string" ? record.content : (record.content?.text || "");
  box.append(title, element("p", "delivery-summary-text", text));
  return box;
}
