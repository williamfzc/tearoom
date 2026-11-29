// The message stream: native-Messages bubbles with per-run avatars, reply
// references, and the copy affordance. ui.js holds the shared DOM primitives
// this reads; app.js wires the room's live status line around it.

import { avatarFill, element, senderHue, timeLabel } from "./ui.js";

const MENTION = /@[\p{L}\p{N}_]+/gu;

function withMentions(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  for (const match of text.matchAll(MENTION)) {
    if (match.index > last) frag.appendChild(document.createTextNode(text.slice(last, match.index)));
    frag.appendChild(element("span", "mention", match[0]));
    last = match.index + match[0].length;
  }
  if (last < text.length) frag.appendChild(document.createTextNode(text.slice(last)));
  return frag;
}

function renderInline(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  for (const match of text.matchAll(/`([^`\n]+)`/g)) {
    if (match.index > last) frag.appendChild(withMentions(text.slice(last, match.index)));
    frag.appendChild(element("code", "inline-code", match[1]));
    last = match.index + match[0].length;
  }
  if (last < text.length) frag.appendChild(withMentions(text.slice(last)));
  return frag;
}

function renderText(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  for (const match of text.matchAll(/```(?:[^\n]*)\n([\s\S]*?)```/g)) {
    if (match.index > last) frag.appendChild(renderInline(text.slice(last, match.index)));
    const pre = element("pre", "msg-code");
    pre.appendChild(element("code", "", match[1].replace(/\n$/, "")));
    frag.appendChild(pre);
    last = match.index + match[0].length;
  }
  if (last < text.length) frag.appendChild(renderInline(text.slice(last)));
  return frag;
}

function contentOf(record) {
  const content = record.content;
  if (typeof content === "string") return { text: content, mentions: [], replyTo: null, progress: null, kind: "text" };
  if (content && typeof content === "object" && typeof content.text === "string") {
    const progress = content.room_progress === "delivered" || content.room_progress === "reopened"
      ? content.room_progress : null;
    return {
      text: content.text, mentions: Array.isArray(content.mentions) ? content.mentions : [],
      replyTo: content.reply_to || null, progress, kind: "text",
    };
  }
  return { text: JSON.stringify(content), mentions: [], replyTo: null, progress: null, kind: "data" };
}

// Clipboard write without the Tauri clipboard plugin: the async API first,
// then the selection fallback the webviews still honor.
function legacyCopy(text) {
  const area = Object.assign(document.createElement("textarea"), { value: text, readOnly: true });
  area.style.cssText = "position:fixed;opacity:0";
  document.body.append(area);
  area.select();
  const copied = document.execCommand("copy");
  area.remove();
  return copied;
}

async function copyText(button, text) {
  let copied = false;
  try {
    await navigator.clipboard.writeText(text);
    copied = true;
  } catch {
    copied = legacyCopy(text);
  }
  button.textContent = copied ? "✓" : "×";
  button.disabled = true;
  setTimeout(() => Object.assign(button, { textContent: "⧉", disabled: false }), 1200);
}

export class MessageList {
  // Native-Messages shape: each run's first bubble carries a round avatar and
  // a name label; own messages sit right. `isRole`/`onRole` wire the click
  // that opens a role sender's panel.
  constructor(list, statusNode, isRole = null, onRole = null) {
    Object.assign(this, { list, statusNode, isRole, onRole, count: 0, lastSeq: 0, lastKey: null, holdUntil: 0 });
    // Authors of the records loaded in this Room, keyed `room#seq`, so a
    // reply reference can name the person instead of the internal id.
    this.authors = new Map();
    this.handoffButton = document.getElementById("room-handoff");
    this.handoffButton.addEventListener("click", () => this.jumpTo(this.handoffSeq, true));
  }

  reset() {
    this.list.replaceChildren();
    this.count = 0;
    this.lastSeq = 0;
    this.lastKey = null;
    this.holdUntil = 0;
    this.authors.clear();
    this.setHandoff(null);
  }

  setHandoff(seq) {
    this.handoffSeq = seq;
    this.handoffButton.hidden = !seq || seq > this.lastSeq;
  }

  status(text, error = false, holdMs = 0) {
    if (!text && Date.now() < this.holdUntil) return;
    this.holdUntil = holdMs > 0 ? Date.now() + holdMs : 0;
    this.statusNode.textContent = text;
    this.statusNode.dataset.state = error ? "error" : holdMs > 0 ? "notice" : "";
  }

  showEmpty(unstaffed = false) {
    const nodes = [element("p", "empty-line", "No messages yet.")];
    if (unstaffed) {
      nodes.push(element("p", "empty-guide", "Use Add participants above, @ a Role below to assign work, or leave a shared note."));
    }
    this.list.replaceChildren(...nodes);
  }

  jumpTo(seq, focus = false) {
    const target = this.list.querySelector(`li[data-seq="${CSS.escape(String(seq))}"]`);
    if (!target) return false;
    if (focus) {
      target.tabIndex = -1;
      target.focus({ preventScroll: true });
    }
    target.scrollIntoView({ behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth", block: "center" });
    target.classList.remove("flash");
    void target.offsetWidth;
    target.classList.add("flash");
    setTimeout(() => target.classList.remove("flash"), 1200);
    return true;
  }

  append(record, me) {
    if (this.count === 0) this.list.replaceChildren();
    const info = contentOf(record);
    const mine = record.author === me;
    const sameRun = record.author === this.lastKey;
    this.lastKey = record.author;
    if (record.room && record.seq) this.authors.set(`${record.room}#${record.seq}`, record.author || "");
    const node = element("li", `msg${mine ? " mine" : ""}`);
    if (record.seq) node.dataset.seq = String(record.seq);
    node.style.setProperty("--sender-h", String(senderHue(record.author || "?")));
    if (sameRun) node.classList.add("run");
    const role = !mine && this.isRole?.(record.author);
    if (!sameRun) {
      const avatar = element(role ? "button" : "span", "avatar msg-avatar");
      if (role) {
        avatar.type = "button";
        avatar.setAttribute("aria-label", `Open @${record.author} terminal`);
        avatar.addEventListener("click", () => this.onRole?.(record.author));
        avatarFill(avatar, record.author, true);
      } else {
        avatar.setAttribute("aria-hidden", "true");
        // People — the account owner included — stay neutral gray; only Bots carry hue.
        avatarFill(avatar, null);
        avatar.textContent = (record.author || "?").slice(0, 1).toUpperCase();
      }
      node.prepend(avatar);
    }
    if (!mine && !sameRun) {
      const meta = element("div", "meta");
      const author = element("span", "author", record.author || "(unnamed)");
      if (role) {
        author.classList.add("link");
        author.title = `Open the @${record.author} panel`;
        author.addEventListener("click", () => this.onRole?.(record.author));
      }
      meta.append(author);
      const time = timeLabel(record.at);
      if (time) meta.append(` · ${time}`);
      node.append(meta);
    }
    if (info.progress) {
      node.append(element("p", `progress-tag ${info.progress}`, info.progress === "delivered" ? "Delivered" : "Reopened"));
    }
    const bubble = element("div", info.kind === "data" ? "bubble data" : "bubble");
    if (info.replyTo) {
      // Name the referenced author once that record is loaded in this Room;
      // the citation keeps the store's id in the title either way.
      const source = this.authors.get(`${info.replyTo.room}#${info.replyTo.seq}`);
      const citation = `↩ ${info.replyTo.room}#${info.replyTo.seq}`;
      const sameRoom = info.replyTo.room === record.room;
      const ref = element(sameRoom ? "button" : "span", "reply-ref", source ? `↩ ${source}` : citation);
      ref.title = citation;
      if (sameRoom) {
        ref.type = "button";
        ref.addEventListener("click", () => this.jumpTo(info.replyTo.seq));
      }
      bubble.append(ref, document.createTextNode(" "));
    }
    if (info.kind === "text") bubble.append(renderText(info.text));
    else bubble.textContent = info.text;
    node.append(bubble);
    if (info.mentions.length) {
      const routes = element("p", "routes", "→ ");
      info.mentions.forEach((name, index) => {
        if (index) routes.append(", ");
        routes.append(element("span", "route", `@${name}`));
      });
      node.append(routes);
    }
    if (role) {
      const jump = element("button", "panel-jump", "▸");
      jump.title = `Open @${record.author}'s live panel`;
      jump.setAttribute("aria-label", jump.title);
      jump.addEventListener("click", () => this.onRole?.(record.author));
      node.append(jump);
    }
    const copy = element("button", "msg-copy", "⧉");
    Object.assign(copy, { type: "button", title: "Copy message" });
    copy.setAttribute("aria-label", "Copy message");
    copy.addEventListener("click", () => copyText(copy, info.text));
    node.append(copy);
    this.list.append(node);
    this.count += 1;
    this.lastSeq = Math.max(this.lastSeq, record.seq);
    if (record.seq === this.handoffSeq) this.handoffButton.hidden = false;
  }
}
