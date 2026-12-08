// Unified Project/Task composer: atomic Bot mentions, IME-safe submission,
// durable drafts, attachments, replies, and plain-text Record serialization.
import { createElement } from "react";
import { mountLegacyView } from "./src/mountLegacyView.ts";
import Document from "@tiptap/extension-document";
import HardBreak from "@tiptap/extension-hard-break";
import History from "@tiptap/extension-history";
import Mention from "@tiptap/extension-mention";
import Paragraph from "@tiptap/extension-paragraph";
import Placeholder from "@tiptap/extension-placeholder";
import Text from "@tiptap/extension-text";
import { ComposerEditor } from "./src/components/ComposerEditor.tsx";
import { createAttachmentController } from "./attachments.js";
import { idempotency } from "./src/ipc/transport.ts";
import { replyChip, replyTarget } from "./reply.js";
import { element } from "./ui.js";

const drafts = new Map();
const mentionPattern = /(?:^|[\s\p{Script=Han}\p{P}\p{S}])[@＠]([\p{L}\p{Nd}][\p{L}\p{Nd}_-]*)/gu;

function plainDoc(text) {
  const content = [];
  String(text || "").split("\n").forEach((line, index) => {
    if (index) content.push({ type: "hardBreak" });
    if (line) content.push({ type: "text", text: line });
  });
  return { type: "doc", content: [{ type: "paragraph", content }] };
}

function inlineText(nodes = []) {
  return nodes.map((node) => {
    if (node.type === "text") return node.text || "";
    if (node.type === "hardBreak") return "\n";
    if (node.type === "mention") return `@${node.attrs?.label || node.attrs?.id || ""}`;
    return inlineText(node.content);
  }).join("");
}

function plainText(doc) {
  const blocks = (nodes) => nodes.map((node) =>
    node.type === "paragraph" ? inlineText(node.content) : blocks(node.content || []),
  ).join("\n");
  return blocks(doc.content || []);
}

function namesIn(text) {
  return new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]));
}

function suggestionRenderer(entry, listId, onOpen) {
  let list, props, editor, active = 0;
  const highlight = () => {
    for (const [index, option] of [...list.children].entries()) {
      option.setAttribute("aria-selected", String(index === active));
    }
    const option = list.children[active];
    editor.view.dom.setAttribute("aria-activedescendant", option?.id || "");
    option?.scrollIntoView({ block: "nearest" });
  };
  const close = () => {
    list?.remove();
    list = null;
    editor?.view.dom.removeAttribute("aria-activedescendant");
    editor?.view.dom.setAttribute("aria-expanded", "false");
    onOpen(false);
  };
  return {
    onStart(start) {
      editor = start.editor;
      list = element("ul", "mention-list");
      list.id = listId;
      list.setAttribute("role", "listbox");
      list.hidden = true;
      entry.append(list);
    },
    onUpdate(update) {
      props = update;
      active = 0;
      list.replaceChildren(...update.items.map((candidate, index) => {
        const option = element("li", "mention-option");
        option.id = `${listId}-${index}`;
        option.setAttribute("role", "option");
        option.append(element("span", "", `@${candidate.name}`));
        if (candidate.purpose) option.append(element("small", "mention-purpose", candidate.purpose));
        option.addEventListener("pointerdown", (event) => event.preventDefault());
        option.addEventListener("click", () => props.command(candidate));
        return option;
      }));
      list.hidden = !update.items.length;
      editor.view.dom.setAttribute("aria-expanded", String(Boolean(update.items.length)));
      onOpen(Boolean(update.items.length));
      if (update.items.length) highlight();
    },
    onKeyDown({ event }) {
      if (event.key === "Escape") { event.stopPropagation(); return true; }
      if (!props?.items.length || event.isComposing || event.keyCode === 229) return false;
      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
        event.preventDefault();
        const delta = event.key === "ArrowUp" ? -1 : 1;
        active = (active + delta + props.items.length) % props.items.length;
        highlight();
        return true;
      }
      if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey) {
        event.preventDefault();
        props.command(props.items[active]);
        return true;
      }
      return false;
    },
    onExit: close,
  };
}

export function createComposer(options) {
  const key = options.storageKey;
  if (!drafts.has(key)) drafts.set(key, { text: "", doc: null, reply: null, attachments: [] });
  const draft = drafts.get(key);
  const form = element("form", options.formClass);
  const replyBar = element("div", "composer-reply");
  replyBar.hidden = true;
  const entry = element("div", "composer-entry");
  const row = element("div", options.rowClass);
  const send = element("button", "primary", options.submitLabel);
  send.type = "submit";
  const listId = `${options.name}-mentions`;
  let attachment, editor, suggestionOpen = false, composing = false;
  let current = { text: (draft.text || "").trim(), names: namesIn(draft.text || "") };

  const showReply = () => {
    replyBar.replaceChildren();
    replyBar.hidden = !draft.reply;
    if (draft.reply) replyBar.append(replyChip(draft.reply, () => {
      draft.reply = null;
      showReply();
      update();
      editor.view.focus();
      editor.commands.focus("end");
    }));
  };
  const update = () => {
    if (!editor || editor.isDestroyed) return;
    const doc = editor.getJSON();
    const raw = plainText(doc);
    current = { text: raw.trim(), names: namesIn(raw) };
    draft.text = raw;
    draft.doc = doc;
    const waiting = draft.attachments.some((item) => item.status !== "ready");
    send.disabled = draft.sending || (!current.text && !draft.attachments.some((item) => item.ref)) || waiting;
    editor.view.dom.dataset.empty = String(!current.text);
    editor.view.dom.dataset.sending = String(Boolean(draft.sending));
    options.onChange?.(current);
  };

  const suggestion = (char) => ({
    char,
    allowedPrefixes: null,
    items: ({ query }) => options.candidates()
      .filter((bot) => bot.name.toLowerCase().startsWith(query.toLowerCase()))
      .map((bot) => ({ ...bot, label: bot.name })),
    allow: () => !composing,
    render: () => suggestionRenderer(entry, listId, (open) => { suggestionOpen = open; }),
  });
  const editorOptions = {
    content: draft.doc || plainDoc(draft.text),
    extensions: [
      Document, Paragraph, Text, HardBreak, History,
      Placeholder.configure({ placeholder: options.placeholder }),
      Mention.configure({
        HTMLAttributes: { class: "mention-chip" },
        deleteTriggerWithBackspace: true,
        suggestions: [suggestion("@"), suggestion("＠")],
      }),
    ],
    editorProps: {
      attributes: {
        class: "composer-input", "aria-label": options.ariaLabel,
        "aria-controls": listId, "aria-autocomplete": "list", "aria-haspopup": "listbox",
        ...(options.description ? { "aria-describedby": options.description.id } : {}),
      },
      handleDOMEvents: {
        compositionstart: () => { composing = true; return false; },
        compositionend: () => { composing = false; return false; },
      },
      handleKeyDown: (_view, event) => {
        if (event.isComposing || event.keyCode === 229 || composing) return false;
        if (event.key === "Enter" && !event.shiftKey && !suggestionOpen) {
          event.preventDefault();
          form.requestSubmit();
          return true;
        }
        return false;
      },
    },
    onUpdate: update,
  };
  mountLegacyView(entry, createElement(ComposerEditor, {
    options: editorOptions,
    onReady: (instance) => { editor = instance; },
  }), form);
  editor.view.dom.setAttribute("name", options.name);
  editor.view.dom.dataset.composer = options.name;
  attachment = createAttachmentController({
    scope: options.scope, id: options.id, input: editor.view.dom,
    items: draft.attachments, onUpdate: update,
  });
  draft.refresh = update;
  showReply();
  update();

  form.append(replyBar, entry, attachment.slot, attachment.feedback, attachment.input, row);
  if (options.description) row.append(attachment.choose, options.description, send);
  else row.append(attachment.choose, send);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (send.disabled || draft.sending) return;
    const text = current.text;
    const to = options.recipients(current.names, draft.reply);
    const replyTo = draft.reply?.seq;
    const refs = attachment.refs();
    const signature = JSON.stringify([text, to, replyTo, refs]);
    if (draft.signature !== signature || !draft.key) {
      draft.signature = signature;
      draft.key = idempotency(options.idempotencyScope);
    }
    const key = draft.key;
    draft.sending = true;
    update();
    const clear = () => {
      if (draft.key === key && current.text === text) {
        draft.sending = false;
        draft.text = ""; draft.doc = null; draft.reply = null;
        draft.key = null; draft.signature = null;
        if (editor && !editor.isDestroyed) {
          editor.commands.clearContent(true);
          showReply();
        }
      }
      attachment.clearSent(refs);
      update();
    };
    try {
      await options.send({ text, to, replyTo, attachments: refs, key }, clear, send);
    } finally {
      draft.sending = false;
      draft.refresh?.();
    }
  });

  return {
    form,
    replyTo(record, author) {
      draft.reply = replyTarget(record, author);
      showReply();
      update();
      editor.view.focus();
      editor.commands.focus("end");
    },
  };
}
