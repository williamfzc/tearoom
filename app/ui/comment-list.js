// Chronological full-width Markdown comment cards (supports brief-card styling and inline file previews).
import { findMentionedFiles, renderPreviewTrigger } from "./media-preview.js";
import { avatarFill, element, formatTime, renderRichText } from "./ui.js";

export function createCommentList(container, { onJump, onOpenRoom, onReplyBot = null, markFirstAsBrief = false }) {
  const cardsBySeq = new Map();
  let roomDetail = null;
  let shownFiles = new Set();

  function textOf(record) {
    const content = record.content;
    const isObj = content && typeof content === "object";
    return typeof content === "string" ? content : (isObj && typeof content.text === "string" ? content.text : JSON.stringify(content, null, 2));
  }

  function render(records, detail, allBots) {
    roomDetail = detail;
    cardsBySeq.clear();
    shownFiles = new Set();
    const lastMention = new Map();
    if (detail?.id && detail.files?.length) {
      for (const r of records) {
        for (const f of findMentionedFiles(textOf(r), detail.files)) lastMention.set(f, r.seq);
      }
    }
    container.replaceChildren(...records.map((r, idx) => buildCard(r, allBots, markFirstAsBrief && idx === 0, lastMention)));
  }

  function append(records, detail, allBots) {
    if (detail) roomDetail = detail;
    for (const r of records) {
      if (!cardsBySeq.has(r.seq)) {
        container.append(buildCard(r, allBots, false, null));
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

  function buildCard(record, allBots, isBrief, lastMention) {
    const content = record.content;
    const isObj = content && typeof content === "object";
    const isChildEvent = record.author === "tearoom" && isObj && content.type === "child_progress";

    const text = textOf(record);
    const isOwnerAsk = Boolean(roomDetail?.ownerAskSeq && record.seq === roomDetail.ownerAskSeq);
    const isVerdict = (isObj && content.room_progress === "delivered") || /\bPASS\b/.test(text);
    let cls = "comment-card";
    if (isOwnerAsk) cls += " owner-ask-card";
    else if (isBrief) cls += " brief-card";
    else if (isChildEvent) cls += " child-event";
    else if (isVerdict) cls += " verdict";

    const card = element("article", cls);
    card.dataset.seq = String(record.seq);
    cardsBySeq.set(record.seq, card);

    const botMap = new Map((allBots || []).map((b) => [b.id, b.name]));
    const authorName = record.author === "owner" ? "Owner" : record.author === "tearoom" ? "Tearoom" : (botMap.get(record.author) || record.author);

    const head = element("div", "comment-head");
    const av = element("span", "avatar");
    avatarFill(av, authorName, record.author !== "owner");
    head.append(av, element("span", "comment-author", authorName), element("span", "", `#${record.seq} · ${formatTime(record.at)}`));
    if (isBrief) head.append(element("span", "progress-tag", "Brief"));

    if (isObj && Array.isArray(content.mentions) && content.mentions.length) {
      const hasOwner = content.mentions.includes("owner");
      const names = content.mentions.map((id) => (id === "owner" ? "@you" : `@${botMap.get(id) || id}`)).join(", ");
      head.append(element("span", hasOwner ? "wake-badge owner-ask" : "wake-badge", hasOwner ? names : `→ ${names}`));
    }
    if (isOwnerAsk && onReplyBot) {
      const replyBtn = element("button", "reply-jump owner-reply-btn", "Reply");
      replyBtn.type = "button";
      replyBtn.addEventListener("click", () => onReplyBot(record.author));
      head.append(replyBtn);
    }
    if (isObj && content.room_progress) {
      const pTag = element("span", "progress-tag", String(content.room_progress));
      pTag.dataset.stage = String(content.room_progress);
      head.append(pTag);
    }
    if (isObj && content.reply_to?.seq) {
      const jump = element("button", "reply-jump", `↩ #${content.reply_to.seq}`);
      jump.type = "button";
      jump.addEventListener("click", () => onJump?.(content.reply_to.seq));
      head.append(jump);
    }
    card.append(head);

    if (isChildEvent) {
      const numPrefix = content.child_number ? `#${content.child_number} ` : "";
      const link = element("button", "parent-crumb", `${numPrefix}${content.child_title || content.child_room} → ${content.progress}`);
      link.type = "button";
      link.addEventListener("click", () => onOpenRoom?.(content.child_room));
      const body = element("div", "comment-body");
      renderRichText(body, content.text || "");
      card.append(link, body);
      return card;
    }

    const body = element("div", "comment-body");
    renderRichText(body, text);
    card.append(body);

    const mediaFiles = roomDetail?.id ? findMentionedFiles(text, roomDetail.files).filter((file) => {
      if (lastMention) return lastMention.get(file) === record.seq && !isBrief;
      if (shownFiles.has(file)) return false;
      shownFiles.add(file);
      return true;
    }) : [];
    if (mediaFiles.length) {
      for (const file of mediaFiles) shownFiles.add(file);
      const mediaWrap = element("div", "comment-previews");
      for (const file of mediaFiles) mediaWrap.append(renderPreviewTrigger(roomDetail.id, file));
      card.append(mediaWrap);
    }
    return card;
  }

  return { render, append, flash };
}
