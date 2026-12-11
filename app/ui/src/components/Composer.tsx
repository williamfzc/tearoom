/**
 * Shared Project and Task Record composer with durable drafts and TipTap input.
 * Features own routing and send policy; this component owns editing state.
 */
import { forwardRef, useCallback, useImperativeHandle, useMemo, useRef, useState } from "react";
import { EditorContent, useEditor } from "@tiptap/react";
import type { Editor, JSONContent } from "@tiptap/core";
import type { FormEvent, ReactNode } from "react";
import Document from "@tiptap/extension-document";
import HardBreak from "@tiptap/extension-hard-break";
import History from "@tiptap/extension-history";
import Mention from "@tiptap/extension-mention";
import Paragraph from "@tiptap/extension-paragraph";
import Placeholder from "@tiptap/extension-placeholder";
import Text from "@tiptap/extension-text";
import { idempotency } from "../ipc/transport";
import { followUpForKey, sendModePreference } from "../state/sendMode";
import type { AttachmentRef, BotSummary, RecordDto } from "../ipc/types";
import { Attachments, type AttachmentHandle, type AttachmentState } from "./Attachments";
import { Icon } from "./Icon";
import { replyTarget, type ReplyTarget } from "./Reply";

export interface ComposerHandle { replyTo(record: RecordDto, authorName?: string): void }
export interface ComposerSend { text: string; to?: string[]; replyTo?: number; attachments: AttachmentRef[]; key: string; followUp?: boolean }
export interface ComposerProps {
  scope: "project" | "task"; id: string; storageKey: string; name: string;
  formClass: string; rowClass: string; ariaLabel: string; submitLabel: string; placeholder: string;
  candidates: BotSummary[];
  recipients(names: Set<string>, reply: ReplyTarget | null): string[] | undefined;
  send(payload: ComposerSend, clear: () => void, button: HTMLButtonElement): Promise<void>;
  description?: ReactNode;
  onChange?(value: { text: string; names: Set<string> }): void;
}

interface Draft { text: string; doc: JSONContent | null; reply: ReplyTarget | null; sending: boolean; key: string | null; signature: string | null }
const drafts = new Map<string, Draft>();
const mentionPattern = /(?:^|[\s\p{Script=Han}\p{P}\p{S}])[@＠]([\p{L}\p{Nd}][\p{L}\p{Nd}_-]*)/gu;
const plainDoc = (text: string): JSONContent => ({ type: "doc", content: [{ type: "paragraph", content: String(text).split("\n").flatMap((line, i) => [...(i ? [{ type: "hardBreak" }] : []), ...(line ? [{ type: "text", text: line }] : [])]) }] });
const docText = (doc: JSONContent): string => {
  const walk = (nodes: JSONContent[] = []): string => nodes.map((node) => node.type === "text" ? node.text || "" : node.type === "hardBreak" ? "\n" : node.type === "mention" ? `@${node.attrs?.label || node.attrs?.id || ""}` : walk(node.content || [])).join("");
  return (doc.content || []).map((node) => walk([node])).join("\n");
};

export const Composer = forwardRef<ComposerHandle, ComposerProps>(function Composer(props, ref) {
  const [draft, setDraft] = useState(() => drafts.get(props.storageKey) || { text: "", doc: null, reply: null, sending: false, key: null, signature: null });
  drafts.set(props.storageKey, draft);
  const suggestionOpenRef = useRef(false);
  const [attachments, setAttachments] = useState<AttachmentState>({ total: 0, ready: 0, waiting: 0 });
  const candidatesRef = useRef(props.candidates);
  const composingRef = useRef(false);
  // The key handler below lives in TipTap's one-time config; the intent is
  // captured per keystroke and consumed by the next submit (Enter or button).
  const followUpRef = useRef<boolean | null>(null);
  candidatesRef.current = props.candidates;
  const storageKeyRef = useRef(props.storageKey);
  storageKeyRef.current = props.storageKey;
  const formRef = useRef<HTMLFormElement>(null);
  const submitRef = useRef<HTMLButtonElement>(null);
  const attachmentRef = useRef<AttachmentHandle>(null);
  const suggestions = useMemo(() => ["@", "＠"].map((char) => ({
    char, allowedPrefixes: null,
    items: ({ query }: { query: string }) => candidatesRef.current.filter((bot) => bot.name.toLowerCase().startsWith(query.toLowerCase())).map((bot) => ({ ...bot, label: bot.name })),
    allow: () => !composingRef.current,
    render: () => {
      let list: HTMLUListElement | null = null; let active = 0; let current: any; let editor: Editor;
      const close = () => { list?.remove(); list = null; editor?.view.dom.removeAttribute("aria-activedescendant"); editor?.view.dom.setAttribute("aria-expanded", "false"); suggestionOpenRef.current = false; };
      const highlight = () => { if (!list) return; [...list.children].forEach((item, index) => item.setAttribute("aria-selected", String(index === active))); const item = list.children[active] as HTMLElement | undefined; editor.view.dom.setAttribute("aria-activedescendant", item?.id || ""); item?.scrollIntoView({ block: "nearest" }); };
      return { onStart: ({ editor: instance }: any) => { editor = instance; list = document.createElement("ul"); list.className = "mention-list"; list.id = `${props.name}-mentions`; list.setAttribute("role", "listbox"); editor.view.dom.insertAdjacentElement("afterend", list); },
        onUpdate: (update: any) => { current = update; active = 0; if (!list) return; list.replaceChildren(...update.items.map((item: BotSummary & { label: string }, index: number) => { const option = document.createElement("li"); option.id = `${list!.id}-${index}`; option.className = "mention-option"; option.setAttribute("role", "option"); option.append(document.createTextNode(`@${item.name}`)); if (item.purpose) { const small = document.createElement("small"); small.className = "mention-purpose"; small.textContent = item.purpose; option.append(small); } option.addEventListener("pointerdown", (event) => event.preventDefault()); option.addEventListener("click", () => current.command(item)); return option; })); editor.view.dom.setAttribute("aria-expanded", String(Boolean(update.items.length))); suggestionOpenRef.current = Boolean(update.items.length); if (update.items.length) highlight(); },
        onKeyDown: ({ event }: any) => { if (event.key === "Escape") { event.stopPropagation(); return true; } if (!current?.items.length || event.isComposing || event.keyCode === 229) return false; if (event.key === "ArrowUp" || event.key === "ArrowDown") { event.preventDefault(); active = (active + (event.key === "ArrowUp" ? -1 : 1) + current.items.length) % current.items.length; highlight(); return true; } if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey) { event.preventDefault(); current.command(current.items[active]); return true; } return false; }, onExit: close };
    },
  })), [props.name]);
  const onChangeRef = useRef(props.onChange);
  onChangeRef.current = props.onChange;
  const update = useCallback((editor: Editor) => {
    const doc = editor.getJSON(); const text = docText(doc);
    setDraft((current) => {
      const next = { ...current, text, doc };
      drafts.set(storageKeyRef.current, next);
      return next;
    });
    onChangeRef.current?.({ text: text.trim(), names: new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]!)) });
  }, []);
  const editor = useEditor({ content: draft.doc || plainDoc(draft.text), extensions: [Document, Paragraph, Text, HardBreak, History, Placeholder.configure({ placeholder: props.placeholder }), Mention.configure({ HTMLAttributes: { class: "mention-chip" }, deleteTriggerWithBackspace: true, suggestions })], editorProps: { attributes: { class: "composer-input", "aria-label": props.ariaLabel, "aria-controls": `${props.name}-mentions`, "aria-autocomplete": "list", "aria-haspopup": "listbox", name: props.name, "data-composer": props.name }, handleDOMEvents: { compositionstart: () => { composingRef.current = true; return false; }, compositionend: () => { composingRef.current = false; return false; } }, handleKeyDown: (_view, event) => { if (event.isComposing || event.keyCode === 229 || composingRef.current) return false; if (event.key === "Enter" && !event.shiftKey && !event.altKey && !suggestionOpenRef.current) { event.preventDefault(); followUpRef.current = followUpForKey(sendModePreference(), event); formRef.current?.requestSubmit(); return true; } return false; } }, onUpdate: ({ editor: instance }) => update(instance), immediatelyRender: true });
  useImperativeHandle(ref, () => ({ replyTo(record, authorName) { setDraft((current) => { const next = { ...current, reply: replyTarget(record, authorName) }; drafts.set(storageKeyRef.current, next); return next; }); if (editor && !editor.isDestroyed) { editor.view.focus(); editor.commands.focus("end"); } } }), [editor]);
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const followUp = followUpRef.current ?? followUpForKey(sendModePreference(), { metaKey: false, ctrlKey: false });
    followUpRef.current = null;
    if (!editor || draft.sending) return;
    const rawDoc = editor.getJSON();
    const text = docText(rawDoc).trim();
    const names = new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]!));
    const attachments = attachmentRef.current?.refs() || [];
    if (!text && !attachments.length) return;
    const to = props.recipients(names, draft.reply);
    const replyTo = draft.reply?.seq;
    const signature = JSON.stringify([text, to, replyTo, attachments]);
    const key = draft.signature === signature && draft.key ? draft.key : idempotency(`${props.scope}-send`);
    const saved = { text, doc: rawDoc, reply: draft.reply, key, signature };
    const clearing: Draft = { text: "", doc: null, reply: null, sending: true, key: null, signature: null };
    drafts.set(props.storageKey, clearing);
    setDraft(clearing);
    editor.commands.clearContent(true);
    let succeeded = false;
    try {
      await props.send({ text, to, replyTo, attachments, key, followUp: followUp || undefined }, () => {
        succeeded = true;
        attachmentRef.current?.clearSent(attachments);
      }, submitRef.current!);
    } finally {
      const current = drafts.get(props.storageKey) || clearing;
      if (!succeeded && !current.text.trim() && !docText(editor.getJSON()).trim()) {
        const restored: Draft = { ...saved, sending: false };
        drafts.set(props.storageKey, restored);
        setDraft(restored);
        if (!editor.isDestroyed) editor.commands.setContent(saved.doc);
      } else {
        const done = { ...current, sending: false };
        drafts.set(props.storageKey, done);
        setDraft(done);
      }
    }
  };
  const busy = draft.sending;
  return <form ref={(node) => { formRef.current = node; }} className={`${props.formClass}${busy ? " is-sending" : ""}`} onSubmit={(event) => void submit(event)}>
    {draft.reply && <div className="composer-reply"><span className="reply-target"><span className="reply-target-label">Replying to {draft.reply.author === "owner" ? "You" : `@${draft.reply.name}`}</span><span className="reply-target-excerpt">{draft.reply.excerpt || "Original message unavailable"}</span><button type="button" className="reply-target-cancel" aria-label="Cancel reply" onClick={() => { const next = { ...draft, reply: null }; setDraft(next); drafts.set(props.storageKey, next); }}><Icon name="close" size={13} /></button></span></div>}
    {editor && <div className="composer-entry"><EditorContent editor={editor} /></div>}
    <Attachments ref={attachmentRef} scope={props.scope} id={props.id} name={props.name} editor={editor} onChange={setAttachments} />
    <div className={props.rowClass}>
      <div className="composer-row-start">
        <button type="button" className="icon-button composer-attach" aria-label="Attach files" title="Attach files" onClick={() => attachmentRef.current?.trigger()}><Icon name="attach" size={16} /></button>
        {props.description}
      </div>
      <button ref={submitRef} className={`primary composer-send${busy ? " is-sending" : ""}`} type="submit" aria-label={props.submitLabel} title={props.submitLabel} disabled={busy || (!draft.text.trim() && !attachments.ready) || attachments.waiting > 0}>{busy ? <span className="send-spinner" aria-hidden="true"><Icon name="spinner" size={15} /></span> : <Icon name="send" size={15} />}</button>
    </div>
  </form>;
});

