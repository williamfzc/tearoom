// Chronological full-width Markdown comment cards (no chat bubbles).
import { avatarFill, element, formatTime, renderRichText } from "./ui.js";

export function createCommentList(container, { onJump, onOpenRoom }) {
  const cardsBySeq = new Map();

  function render(records, detail, allBots) {
    cardsBySeq.clear();
    container.replaceChildren(...records.map((r) => buildCard(r, detail, allBots)));
  }

  function append(records, detail, allBots) {
    for (const r of records) {
      if (!cardsBySeq.has(r.seq)) {
        container.append(buildCard(r, detail, allBots));
      }
    }
  }

  function flash(seq) {
    const card = cardsBySeq.get(seq);
    if (!card) return;
    card.scrollIntoView({ behavior: "smooth", block: "center" });
    card.classList.add("flash");
    setTimeout(() => card.classList.remove("flash"), 1400);
  }

  function buildCard(record, detail, allBots) {
    const content = record.content;
    const isObj = content && typeof content === "object";
    const isChildEvent = record.author === "tearoom" && isObj && content.type === "child_progress";

    const card = element("article", isChildEvent ? "comment-card child-event" : "comment-card");
    card.dataset.seq = String(record.seq);
    cardsBySeq.set(record.seq, card);

    const botMap = new Map((allBots || []).map((b) => [b.id, b.name]));
    const authorName = record.author === "owner" ? "Owner" : record.author === "tearoom" ? "Tearoom" : (botMap.get(record.author) || record.author);

    const head = element("div", "comment-head");
    const av = element("span", "avatar");
    avatarFill(av, authorName, record.author !== "owner");
    head.append(av, element("span", "comment-author", authorName), element("span", "", `#${record.seq} · ${formatTime(record.at)}`));

    if (isObj && Array.isArray(content.mentions) && content.mentions.length) {
      const names = content.mentions.map((id) => `@${botMap.get(id) || id}`).join(", ");
      head.append(element("span", "wake-badge", `→ ${names}`));
    }
    if (isObj && content.room_progress) {
      head.append(element("span", "progress-tag", String(content.room_progress).toUpperCase()));
    }
    if (isObj && content.reply_to?.seq) {
      const jump = element("button", "reply-jump", `↩ #${content.reply_to.seq}`);
      jump.type = "button";
      jump.addEventListener("click", () => onJump?.(content.reply_to.seq));
      head.append(jump);
    }
    card.append(head);

    if (isChildEvent) {
      const link = element("button", "parent-crumb", `${content.child_title || content.child_room} → ${content.progress}`);
      link.type = "button";
      link.addEventListener("click", () => onOpenRoom?.(content.child_room));
      const body = element("div", "comment-body");
      renderRichText(body, content.text || "");
      card.append(link, body);
      return card;
    }

    const body = element("div", "comment-body");
    const text = typeof content === "string" ? content : (isObj && typeof content.text === "string" ? content.text : JSON.stringify(content, null, 2));
    renderRichText(body, text);
    card.append(body);
    return card;
  }

  return { render, append, flash };
}
