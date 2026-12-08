// Composer for Bot Direct Chat, including drafts and targeted replies.
import { replyChip, replyTarget } from "./reply.js";
import { createAttachmentController } from "./attachments.js";
import { initMentionInput, mentionedNames } from "./mention.js";
import { idempotency, transport } from "./transport.js";
import { element } from "./ui.js";

const drafts = new Map();

export function projectComposer(project, members, act) {
  const { id } = project;
  if (!drafts.has(id)) drafts.set(id, { text: "", reply: undefined, key: null, attachments: [] });
  const draft = drafts.get(id);
  const recipientId = members[0]?.id || null;
  const form = element("form", "project-composer");
  const input = element("textarea");
  input.name = "project_message";
  input.rows = 1;
  input.value = draft.text;
  input.placeholder = recipientId ? `Message @${members[0].name}…` : "Send a message…";
  input.setAttribute("aria-label", "Direct message");
  const mentionList = element("ul", "mention-list");
  mentionList.id = `project-mentions-${id}`;
  mentionList.setAttribute("role", "listbox");
  mentionList.hidden = true;
  input.setAttribute("aria-controls", mentionList.id);
  const resize = () => {
    input.style.height = "auto";
    input.style.height = `${Math.min(input.scrollHeight, 160)}px`;
  };
  const send = element("button", "primary", "Send");
  send.type = "submit";
  send.disabled = !input.value.trim();
  const updateSend = () => {
    send.disabled = draft.sending || (!input.value.trim() && !draft.attachments.some((item) => item.ref))
      || draft.attachments.some((item) => item.status !== "ready");
    resize();
  };
  const attachment = createAttachmentController({
    scope: "project", id, input, items: draft.attachments, onUpdate: updateSend,
  });

  const row = element("div", "composer-row");
  const recipient = element("div", "project-recipient");
  const showRecipient = () => {
    recipient.replaceChildren();
    if (!draft.reply) return;
    recipient.append(replyChip(draft.reply, () => { draft.reply = undefined; showRecipient(); input.focus(); }));
  };
  input.addEventListener("keydown", (event) => {
    if (suggestions.keydown(event)) { event.stopPropagation(); return; }
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  const suggestions = initMentionInput({
    input, list: mentionList,
    candidates: () => members.map((member) => ({ name: member.name, note: member.purpose || "" })),
    onChoose(name) {
      input.setRangeText(`@${name} `, input.selectionStart, input.selectionEnd, "end");
      draft.text = input.value;
      updateSend();
    },
  });
  input.addEventListener("input", () => { draft.text = input.value; updateSend(); });
  showRecipient();
  queueMicrotask(resize);
  const entry = element("div", "composer-entry");
  entry.append(input, mentionList, attachment.slot, attachment.feedback, attachment.input);
  row.append(attachment.choose, recipient, send);
  form.append(entry, row);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (send.disabled || draft.sending) return;
    const names = mentionedNames(input.value);
    const explicit = members.filter((member) => names.has(member.name)).map((member) => member.id);
    const author = draft.reply?.author;
    const to = author && members.some((member) => member.id === author) ? [author] : explicit.length ? explicit : (recipientId ? [recipientId] : undefined);
    const refs = attachment.refs();
    const signature = JSON.stringify([text, to, draft.reply?.seq, refs]);
    if (draft.signature !== signature || !draft.key) { draft.signature = signature; draft.key = idempotency("project-send"); }
    const key = draft.key;
    draft.sending = true;
    await act(send, () => transport.projectSend({
      project: id, text, to, quiet: !to, replyTo: draft.reply?.seq,
      attachments: refs, idempotencyKey: key,
    }), () => {
      if (draft.text === input.value && input.value.trim() === text && draft.key === key) {
        Object.assign(draft, { text: "", reply: undefined, key: null });
      }
      attachment.clearSent(refs);
    });
    draft.sending = false;
    attachment.refresh();
  });
  return {
    form,
    replyTo(record, author) { draft.reply = replyTarget(record, author); showRecipient(); input.focus(); },
  };
}
