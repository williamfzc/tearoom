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
import { subscribeHostRemoved } from "../ipc/hosts";
import { idempotency } from "../ipc/transport";
import { beginComposerSubmit, followUpForKey, resolveComposerEnter, sameMentionNames, sendModePreference, syncComposerComposing } from "../state/sendMode";
import type { AttachmentRef, BotSummary, RecordDto } from "../ipc/types";
import { Attachments, type AttachmentHandle, type AttachmentState } from "./Attachments";
import { resolveEffectiveReplyTarget, type EffectiveReplyTarget } from "./askState";
import { Icon } from "./Icon";
import { replyTarget, type ReplyTarget } from "./Reply";

export interface ComposerDraftInput { text: string; reply?: ReplyTarget | null; attachments?: AttachmentRef[] }
export interface ComposerHandle {
  replyTo(record: RecordDto, authorName?: string): void;
  hasDraft(): boolean;
  loadDraft(input: ComposerDraftInput): void;
}
export interface ComposerSend { text: string; to?: string[]; replyTo?: number; attachments: AttachmentRef[]; key: string; followUp?: boolean }
export interface ComposerSlashCommand { name: string; usage: string; description: string; disabledReason?: string }
export interface ComposerProps {
  scope: "project" | "task"; id: string; storageKey: string; name: string;
  formClass: string; rowClass: string; ariaLabel: string; submitLabel: string; placeholder: string;
  candidates: BotSummary[]; slashCommands?: ComposerSlashCommand[];
  defaultAskReply?: ReplyTarget | null;
  recipients(names: Set<string>, reply: ReplyTarget | null): string[] | undefined;
  send(payload: ComposerSend, clear: () => void, button: HTMLButtonElement): Promise<void>;
  description?: ReactNode;
  onChange?(value: { text: string; names: Set<string> }): void;
  onSteerQueue?(): Promise<unknown> | unknown;
  stopAction?: { onStop(): void; pending: boolean };
}

interface Draft { text: string; doc: JSONContent | null; reply: ReplyTarget | null; sending: boolean; key: string | null; signature: string | null }
const drafts = new Map<string, Draft>();
const failures = new Map<string, ComposerSend>();
subscribeHostRemoved((workspaceId) => {
  const prefix = `${workspaceId}:`;
  for (const key of drafts.keys()) { if (key.startsWith(prefix)) drafts.delete(key); }
  for (const key of failures.keys()) { if (key.startsWith(prefix)) failures.delete(key); }
});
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
  const mentionListRef = useRef<HTMLUListElement | null>(null);
  const submittingRef = useRef(false);
  const [failure, setFailure] = useState(() => failures.get(props.storageKey));
  const [dismissedAsk, setDismissedAsk] = useState<{ key: string; seq: number } | null>(null);
  const dismissedAskSeq = dismissedAsk?.key === props.storageKey ? dismissedAsk.seq : null;
  const effectiveReply = resolveEffectiveReplyTarget({
    manualReply: draft.reply,
    defaultAskReply: props.defaultAskReply ?? null,
    dismissedAskSeq,
  });
  const namesRef = useRef(new Set<string>());
  const [attachments, setAttachments] = useState<AttachmentState>({ total: 0, ready: 0, waiting: 0 });
  const candidatesRef = useRef(props.candidates);
  const slashRef = useRef(props.slashCommands);
  slashRef.current = props.slashCommands;
  const composingRef = useRef(false);
  const compositionEndedAtRef = useRef(0);
  const submitBlockedRef = useRef(false);
  submitBlockedRef.current = Boolean(submittingRef.current || draft.sending || attachments.waiting > 0 || failure);
  // The key handler below lives in TipTap's one-time config; the intent is
  // captured per keystroke and consumed by the next submit (Enter or button).
  const followUpRef = useRef<boolean | null>(null);
  const modifierSubmitRef = useRef(false);
  const onSteerQueueRef = useRef(props.onSteerQueue);
  onSteerQueueRef.current = props.onSteerQueue;
  candidatesRef.current = props.candidates;
  const storageKeyRef = useRef(props.storageKey);
  storageKeyRef.current = props.storageKey;
  const formRef = useRef<HTMLFormElement>(null);
  const submitRef = useRef<HTMLButtonElement>(null);
  const attachmentRef = useRef<AttachmentHandle>(null);
  const suggestions = useMemo(() => {
    const render = () => {
      let list: HTMLUListElement | null = null; let active = 0; let current: any; let editor: Editor;
      const close = () => { list?.remove(); list = null; mentionListRef.current = null; editor?.view.dom.removeAttribute("aria-activedescendant"); editor?.view.dom.setAttribute("aria-expanded", "false"); suggestionOpenRef.current = false; };
      const highlight = () => { if (!list) return; [...list.children].forEach((item, index) => item.setAttribute("aria-selected", String(index === active))); const item = list.children[active] as HTMLElement | undefined; editor.view.dom.setAttribute("aria-activedescendant", item?.id || ""); item?.scrollIntoView({ block: "nearest" }); };
      return { onStart: ({ editor: instance }: any) => { editor = instance; list = document.createElement("ul"); list.className = "mention-list"; list.id = `${props.name}-mentions`; list.setAttribute("role", "listbox"); mentionListRef.current = list; editor.view.dom.insertAdjacentElement("afterend", list); },
        onUpdate: (update: any) => { current = update; active = 0; if (!list) return; list.replaceChildren(...update.items.map((item: any) => { const option = document.createElement("li"); option.id = `${list!.id}-${update.items.indexOf(item)}`; option.className = "mention-option"; option.setAttribute("role", "option"); option.append(document.createTextNode(item.usage || `@${item.name}`)); const detail = item.disabledReason || item.description || item.purpose; if (detail) { const small = document.createElement("small"); small.className = "mention-purpose"; small.textContent = detail; option.append(small); } option.addEventListener("pointerdown", (event) => event.preventDefault()); option.addEventListener("click", () => current.command(item)); return option; })); editor.view.dom.setAttribute("aria-expanded", String(Boolean(update.items.length))); suggestionOpenRef.current = Boolean(update.items.length); if (update.items.length) highlight(); },
        onKeyDown: ({ event }: any) => { if (event.key === "Escape") { close(); event.stopPropagation(); return true; } if (!current?.items.length) { suggestionOpenRef.current = false; return false; } if (syncComposerComposing(composingRef, event, editor?.view.composing)) return false; if (event.key === "ArrowUp" || event.key === "ArrowDown") { event.preventDefault(); active = (active + (event.key === "ArrowUp" ? -1 : 1) + current.items.length) % current.items.length; highlight(); return true; } if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey) { event.preventDefault(); current.command(current.items[active]); return true; } return false; }, onExit: close };
    };
    return [
      ...["@", "＠"].map((char) => ({ char, allowedPrefixes: null, items: ({ query }: { query: string }) => candidatesRef.current.filter((bot) => bot.name.toLowerCase().startsWith(query.toLowerCase())).map((bot) => ({ ...bot, label: bot.name })), allow: ({ editor: instance }: { editor: Editor }) => !syncComposerComposing(composingRef, {}, instance.view.composing), render })),
      { char: "/", allowedPrefixes: null, items: ({ query }: { query: string }) => (slashRef.current || []).filter((cmd) => cmd.name.startsWith(query.toLowerCase())), allow: ({ editor: instance, range }: { editor: Editor; range: { from: number } }) => range.from === 1 && Boolean(slashRef.current?.length) && !syncComposerComposing(composingRef, {}, instance.view.composing), command: ({ editor: ed, range, props: item }: any) => { ed.chain().focus().insertContentAt(range, item.name === "new" ? "/new" : `/${item.name} `).run(); }, render },
    ];
  }, [props.name]);
  const onChangeRef = useRef(props.onChange);
  onChangeRef.current = props.onChange;
  const update = useCallback((editor: Editor) => {
    const doc = editor.getJSON(); const text = docText(doc);
    setDraft((current) => {
      const next = { ...current, text, doc };
      drafts.set(storageKeyRef.current, next);
      return next;
    });
    const names = new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]!));
    if (!sameMentionNames(names, namesRef.current)) { namesRef.current = names; onChangeRef.current?.({ text: text.trim(), names }); }
  }, []);
  const handleEnterKey = useCallback((view: { composing: boolean }, event: KeyboardEvent, recentCompositionEnd = false) => {
    const action = resolveComposerEnter(event, {
      composing: composingRef,
      viewComposing: view.composing,
      suggestionOpen: suggestionOpenRef,
      mentionList: mentionListRef.current,
      submitBlocked: submittingRef.current || submitBlockedRef.current,
      recentCompositionEnd,
    });
    if (action === "passthrough") return false;
    event.preventDefault();
    if (action === "block") return true;
    modifierSubmitRef.current = event.metaKey || event.ctrlKey;
    followUpRef.current = followUpForKey(sendModePreference(), event);
    formRef.current?.requestSubmit();
    return true;
  }, []);
  const editor = useEditor({ content: draft.doc || plainDoc(draft.text), extensions: [Document, Paragraph, Text, HardBreak, History, Placeholder.configure({ placeholder: props.placeholder }), Mention.configure({ HTMLAttributes: { class: "mention-chip" }, deleteTriggerWithBackspace: true, suggestions })], editorProps: { attributes: { class: "composer-input", "aria-label": props.ariaLabel, "aria-controls": `${props.name}-mentions`, "aria-autocomplete": "list", "aria-haspopup": "listbox", name: props.name, "data-composer": props.name }, handleDOMEvents: { compositionstart: () => { composingRef.current = true; return false; }, compositionend: () => { composingRef.current = false; compositionEndedAtRef.current = Date.now(); return false; }, blur: () => { composingRef.current = false; suggestionOpenRef.current = false; return false; } }, handleKeyDown: (view, event) => handleEnterKey(view, event) }, onUpdate: ({ editor: instance }) => update(instance), immediatelyRender: true });
  useImperativeHandle(ref, () => ({
    replyTo(record, authorName) {
      setDraft((current) => { const next = { ...current, reply: replyTarget(record, authorName) }; drafts.set(storageKeyRef.current, next); return next; });
      if (editor && !editor.isDestroyed) { editor.view.focus(); editor.commands.focus("end"); }
    },
    hasDraft() {
      const editorText = editor && !editor.isDestroyed ? docText(editor.getJSON()).trim() : "";
      const storedText = (drafts.get(storageKeyRef.current)?.text || "").trim();
      const attached = attachmentRef.current?.refs().length ?? 0;
      return Boolean(editorText || storedText || attached > 0 || attachments.total > 0);
    },
    loadDraft({ text, reply, attachments: refs }) {
      composingRef.current = false;
      suggestionOpenRef.current = false;
      const doc = plainDoc(text);
      const next: Draft = { text, doc, reply: reply ?? null, sending: false, key: null, signature: null };
      drafts.set(storageKeyRef.current, next);
      setDraft(next);
      attachmentRef.current?.restoreRefs(refs || []);
      if (editor && !editor.isDestroyed) {
        editor.commands.setContent(doc);
        editor.view.focus();
        editor.commands.focus("end");
      }
      const names = new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]!));
      if (!sameMentionNames(names, namesRef.current)) { namesRef.current = names; onChangeRef.current?.({ text: text.trim(), names }); }
    },
  }), [editor, attachments.total]);
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const modified = modifierSubmitRef.current;
    modifierSubmitRef.current = false;
    const followUp = followUpRef.current ?? followUpForKey(sendModePreference(), { metaKey: false, ctrlKey: false });
    followUpRef.current = null;
    if (!editor || submittingRef.current || draft.sending || attachments.waiting > 0 || failure) return;
    const rawDoc = editor.getJSON();
    const text = docText(rawDoc).trim();
    const names = new Set(Array.from(text.matchAll(mentionPattern), (match) => match[1]!));
    const attached = attachmentRef.current?.refs() || [];
    if (!text && !attached.length) {
      if (modified && attachments.waiting === 0 && onSteerQueueRef.current) {
        await onSteerQueueRef.current();
      }
      return;
    }
    if (!beginComposerSubmit(submittingRef, attachments.waiting)) return;
    const activeReply = effectiveReply?.target ?? null;
    const to = props.recipients(names, activeReply);
    const replyTo = activeReply?.seq;
    const signature = JSON.stringify([text, to, replyTo, attached]);
    const key = draft.signature === signature && draft.key ? draft.key : idempotency(`${props.scope}-send`);
    const saved = { text, doc: rawDoc, reply: draft.reply, key, signature };
    const clearing: Draft = { text: "", doc: null, reply: null, sending: true, key: null, signature: null };
    drafts.set(props.storageKey, clearing);
    setDraft(clearing);
    composingRef.current = false;
    suggestionOpenRef.current = false;
    editor.commands.clearContent(true);
    let succeeded = false;
    const payload = { text, to, replyTo, attachments: attached, key, followUp: followUp || undefined };
    try {
      await props.send(payload, () => {
        succeeded = true;
        attachmentRef.current?.clearSent(attached);
      }, submitRef.current!);
    } catch { /* The failed payload remains available for retry. */ } finally {
      submittingRef.current = false;
      const current = drafts.get(props.storageKey) || clearing;
      if (!succeeded && !current.text.trim() && !docText(editor.getJSON()).trim()) {
        const restored: Draft = { ...saved, sending: false };
        drafts.set(props.storageKey, restored);
        setDraft(restored);
        if (!editor.isDestroyed) editor.commands.setContent(saved.doc);
      } else {
        if (!succeeded) { failures.set(props.storageKey, payload); setFailure(payload); }
        const done = { ...current, sending: false };
        drafts.set(props.storageKey, done);
        setDraft(done);
      }
    }
  };
  const retry = async () => {
    if (!failure || submittingRef.current) return;
    submittingRef.current = true;
    setDraft((current) => ({ ...current, sending: true }));
    try { await props.send(failure, () => { attachmentRef.current?.clearSent(failure.attachments); failures.delete(props.storageKey); setFailure(undefined); }, submitRef.current!); }
    catch { /* Keep the failed payload for another attempt. */ }
    finally { submittingRef.current = false; setDraft((current) => ({ ...current, sending: false })); }
  };
  const busy = draft.sending;
  const stopInSlot = Boolean(props.stopAction && !draft.text.trim() && attachments.total === 0 && !busy);
  const stopLabel = props.stopAction?.pending ? "Stopping…" : "Stop";
  return <form ref={(node) => { formRef.current = node; }} className={`${props.formClass}${busy ? " is-sending" : ""}`} onSubmit={(event) => void submit(event)}>
    {failure && <div role="alert">Message failed to send. Your new draft is preserved. <button type="button" disabled={busy} onClick={() => void retry()}>Retry failed message</button></div>}
    {effectiveReply && <ComposerReplyBar reply={effectiveReply} onDismiss={() => {
      if (effectiveReply.source === "manual") {
        const next = { ...draft, reply: null };
        setDraft(next);
        drafts.set(props.storageKey, next);
      } else {
        setDismissedAsk({ key: props.storageKey, seq: effectiveReply.target.seq });
      }
    }} />}
    {editor && <div className="composer-entry" onKeyDown={(event) => {
      if (event.defaultPrevented || editor.isDestroyed) return;
      if (handleEnterKey(editor.view, event.nativeEvent, Date.now() - compositionEndedAtRef.current < 30)) event.preventDefault();
    }}><EditorContent editor={editor} /></div>}
    <Attachments ref={attachmentRef} scope={props.scope} id={props.id} name={props.name} editor={editor} onChange={setAttachments} />
    <div className={props.rowClass}>
      <div className="composer-row-start">
        <button type="button" className="icon-button composer-attach" aria-label="Attach files" title="Attach files" onClick={() => attachmentRef.current?.trigger()}><Icon name="attach" size={16} /></button>
        {props.description}
        {stopInSlot && props.stopAction?.pending && <span role="status">Stopping…</span>}
        {props.stopAction && !stopInSlot && <button type="button" className="secondary composer-stop-inline" disabled={props.stopAction.pending} onClick={props.stopAction.onStop}>{stopLabel}</button>}
      </div>
      <button ref={submitRef} className={`${stopInSlot ? "secondary composer-stop" : "primary"} composer-send${busy ? " is-sending" : ""}`} type={stopInSlot ? "button" : "submit"} aria-label={stopInSlot ? stopLabel : props.submitLabel} title={stopInSlot ? stopLabel : props.submitLabel} onClick={stopInSlot ? props.stopAction?.onStop : undefined} disabled={stopInSlot ? props.stopAction?.pending : busy || Boolean(failure) || (!draft.text.trim() && !attachments.ready) || attachments.waiting > 0}>{stopInSlot ? <Icon name="stop" size={15} /> : busy ? <span className="send-spinner" aria-hidden="true"><Icon name="spinner" size={15} /></span> : <Icon name="send" size={15} />}</button>
    </div>
  </form>;
});

export function ComposerReplyBar({ reply, onDismiss }: { reply: EffectiveReplyTarget; onDismiss(): void }) {
  const { target, source } = reply;
  const isAsk = source === "ask";
  const label = isAsk
    ? `Replying to Ask e${target.seq}`
    : `Replying to ${target.author === "owner" ? "You" : `@${target.name}`}`;
  const excerpt = target.excerpt || (isAsk ? "Answer in composer" : "Original message unavailable");
  return (
    <div className={`composer-reply${isAsk ? " is-ask" : ""}`} data-reply-source={source} data-reply-seq={target.seq}>
      <span className="reply-target">
        <span className="reply-target-label">{label}</span>
        <span className="reply-target-excerpt">{excerpt}</span>
        <button
          type="button"
          className="reply-target-cancel"
          aria-label={isAsk ? `Dismiss Ask e${target.seq} reply` : "Cancel reply"}
          title={isAsk ? "Send as normal message instead" : "Cancel reply"}
          onClick={onDismiss}
        >
          <Icon name="close" size={13} />
        </button>
      </span>
    </div>
  );
}

