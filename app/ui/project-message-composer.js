// Bot Direct Chat composer: Project-specific recipient routing and mutation feedback.
import { createComposer } from "./composer.js";
import { transport } from "./src/ipc/transport.ts";

export function projectComposer(project, members, act) {
  const { id } = project;
  const recipientId = members[0]?.id || null;
  return createComposer({
    storageKey: `project:${id}`,
    scope: "project", id, name: "project_message",
    formClass: "project-composer", rowClass: "composer-row",
    ariaLabel: "Direct message", submitLabel: "Send",
    placeholder: recipientId ? `Message @${members[0].name}…` : "Send a message…",
    idempotencyScope: "project-send",
    candidates: () => members,
    recipients(names, reply) {
      const explicit = members.filter((member) => names.has(member.name)).map((member) => member.id);
      const author = reply?.author;
      if (author && members.some((member) => member.id === author)) return [author];
      return explicit.length ? explicit : (recipientId ? [recipientId] : undefined);
    },
    async send({ text, to, replyTo, attachments, key }, clear, send) {
      await act(send, () => transport.projectSend({
        project: id, text, to, quiet: !to, replyTo, attachments, idempotencyKey: key,
      }), clear);
    },
  });
}
