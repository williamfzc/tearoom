/**
 * React host for the shared TipTap composer editor.
 * React owns editor creation and destruction for legacy composer islands.
 */
import { useLayoutEffect } from "react";
import type { Editor } from "@tiptap/core";
import { EditorContent, useEditor, type UseEditorOptions } from "@tiptap/react";

interface Props {
  options: UseEditorOptions;
  onReady(editor: Editor | null): void;
}

export function ComposerEditor({ options, onReady }: Props) {
  const editor = useEditor({ ...options, immediatelyRender: true });
  useLayoutEffect(() => {
    if (!editor) return;
    onReady(editor);
    return () => onReady(null);
  }, [editor, onReady]);
  return <EditorContent editor={editor} />;
}
