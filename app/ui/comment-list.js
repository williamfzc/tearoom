// Chronological full-width Markdown comment cards: brief, owner asks (open or answered), and folded child events.
import { findMentionedFiles, renderPreviewTrigger } from "./media-preview.js";
import { avatarFill, element, formatTime, renderRichText } from "./ui.js";

const isChildEvent = (r) => r.author === "tearoom" && r.content && typeof r.content === "object" && r.content.type === "child_progress";

export function createCommentList(container, {
  onJump,
  onOpenRoom,
  onOpenRecord = null,
  onAnswer = null,
  markFirstAsBrief = false,
}) {
  const cardsBySeq = new Map();
  let roomDetail = null;
  let allBots = [];
  let records = [];
  let shownFiles = new Set();

  function textOf(record) {
    const content = record.content;
    const isObj = content && typeof content === "object";
    return typeof content === "string" ? content : (isObj && typeof content.text === "string" ? content.text : JSON.stringify(content, null, 2));
  }

  /// Adjacent child events of one task fold into one card; everything else stands alone.
  function itemsOf(list) {
    const items = [];
    for (const record of list) {
      const last = items[items.length - 1];
      if (isChildEvent(record) && last?.events && last.events[0].content.child_room === record.content.child_room) last.events.push(record);
      else if (isChildEvent(record)) items.push({ events: [record] });
      else items.push({ record });
    }
    return items;
  }

  function buildItem(item, isBrief, lastMention) {
    return item.events ? buildChildEventCard(item.events) : buildCard(item.record, isBrief, lastMention);
  }

  function render(list, detail, bots) {
    roomDetail = detail;
    allBots = bots || [];
    records = list || [];
    cardsBySeq.clear();
    shownFiles = new Set();
    const lastMention = new Map();
    if (detail?.id && detail.files?.length) {
      for (const r of records) {
        for (const f of findMentionedFiles(textOf(r), detail.files)) lastMention.set(f, r.seq);
      }
    }
    container.replaceChildren(...itemsOf(records).map((item, idx) => buildItem(item, markFirstAsBrief && idx === 0, lastMention)));
  }

  function append(newRecords, detail, bots) {
    if (detail) roomDetail = detail;
    const fresh = (newRecords || []).filter((r) => !cardsBySeq.has(r.seq));
    if (!fresh.length) return;
    const tail = records[records.length - 1];
    const joinsFold = isChildEvent(fresh[0]) && isChildEvent(tail)
      && tail.content.child_room === fresh[0].content.child_room;
    records = records.concat(fresh);
    const answersAsk = fresh.some((record) => record.author === "owner");
    if (joinsFold || answersAsk) return render(records, roomDetail, bots || allBots);
    for (const item of itemsOf(fresh)) container.append(buildItem(item, false, null));
  }

  function flash(seq) {
    const card = cardsBySeq.get(seq);
    if (!card) return;
    card.scrollIntoView({ behavior: "smooth", block: "center" });
    card.classList.add("flash");
    setTimeout(() => card.classList.remove("flash"), 1400);
  }

  /// The owner Record that answered an ask by reference, once there is one.
  function answerTo(askSeq) {
    if (roomDetail?.answeredAsks) {
      return records.find((r) => r.seq === roomDetail.answeredAsks[askSeq]) || null;
    }
    return records.find((r) => r.author === "owner" && r.content?.reply_to?.room === roomDetail?.id
      && r.content.reply_to.seq === askSeq) || null;
  }

  function buildChildEventCard(events) {
    const first = events[0].content;
    const card = element("article", "comment-card child-event");
    for (const event of events) cardsBySeq.set(event.seq, card);
    const head = element("div", "comment-head");
    const av = element("span", "avatar");
    avatarFill(av, "Tearoom", false);
    head.append(av, element("span", "comment-author", "Tearoom"), element("span", "", `#${events[0].seq} · ${formatTime(events[events.length - 1].at)}`));
    card.append(head);

    // Every stage stays a link to the Record that caused it, so a fold never hides an event.
    const line = element("div", "comment-body child-event-line");
    const chain = element("span", "event-chain");
    for (const event of events) {
      if (chain.childElementCount) chain.append(element("span", "event-arrow", "→"));
      const step = Object.assign(element("button", "progress-tag event-step", String(event.content.progress)), {
        type: "button", title: "Open the Record behind this stage",
      });
      step.dataset.stage = String(event.content.progress);
      step.addEventListener("click", () => (onOpenRecord || ((roomId) => onOpenRoom?.(roomId)))(event.content.child_room, event.content.source_seq));
      chain.append(step);
    }
    const title = first.child_title || first.child_room;
    const open = Object.assign(element("button", "reply-jump", `#${first.child_number} ${title}`), { type: "button" });
    open.addEventListener("click", () => onOpenRoom?.(first.child_room));
    line.append(open, chain);
    card.append(line);
    const body = element("div", "comment-body");
    renderRichText(body, events[events.length - 1].content.text || "");
    card.append(body);
    return card;
  }

  /// Numbered choices of an ask; open ones answer on click, answered ones mark the choice.
  function buildAskBox(record, ask, answer) {
    const box = element("div", "ask-box");
    const rawOptions = record.content.ask?.options;
    const options = ask?.options || (Array.isArray(rawOptions) ? rawOptions.filter((item) => typeof item === "string" && item.trim()) : []);
    const answerText = answer ? textOf(answer) : "";
    let sending = false;
    const submit = async (text) => {
      if (!onAnswer || sending) return;
      sending = true;
      try { await onAnswer(ask, text); }
      finally { sending = false; }
    };
    options.forEach((option, idx) => {
      const chosen = Boolean(answer) && answerText === option;
      const btn = Object.assign(element("button", chosen ? "ask-option chosen" : "ask-option", `${idx + 1}  ${option}`), {
        type: "button", disabled: !ask || !onAnswer,
      });
      if (ask) btn.addEventListener("click", () => submit(option));
      box.append(btn);
    });
    if (ask && onAnswer) {
      const form = element("form", "ask-answer");
      const input = Object.assign(document.createElement("input"), {
        className: "text-input", placeholder: "Answer in your own words…", autocomplete: "off",
      });
      input.setAttribute("aria-label", `Answer #${ask.seq}`);
      form.append(input, Object.assign(element("button", "secondary", "Send answer"), { type: "submit" }));
      form.addEventListener("submit", (e) => {
        e.preventDefault();
        if (input.value.trim()) submit(input.value.trim());
      });
      box.append(form);
    }
    if (answer) {
      // Answered asks stay as receipts naming the owner Record that answered them.
      const receipt = element("div", "ask-receipt");
      receipt.append(element("span", "ask-receipt-label", "Answered"), element("span", "ask-receipt-text", answerText));
      const jump = Object.assign(element("button", "reply-jump", `↩ #${answer.seq}`), { type: "button" });
      jump.addEventListener("click", () => onJump?.(answer.seq));
      receipt.append(jump);
      box.append(receipt);
    }
    return box;
  }

  function buildCard(record, isBrief, lastMention) {
    const content = record.content;
    const isObj = content && typeof content === "object";
    const text = textOf(record);
    const isAsk = isObj && record.author !== "owner" && record.author !== "tearoom"
      && Array.isArray(content.mentions) && content.mentions.includes("owner");
    const ask = isAsk ? (roomDetail?.openAsks?.find((a) => a.seq === record.seq) || null) : null;
    const answer = isAsk && !ask ? answerTo(record.seq) : null;
    // Only a recorded `delivered` is a delivery; words in the text never make one.
    const isVerdict = isObj && content.room_progress === "delivered";
    let cls = "comment-card";
    if (isAsk) cls += " owner-ask-card";
    else if (isBrief) cls += " brief-card";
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

    const body = element("div", "comment-body");
    renderRichText(body, text);
    card.append(body);

    if (isAsk && (ask || answer)) card.append(buildAskBox(record, ask, answer));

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
