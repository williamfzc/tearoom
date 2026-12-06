// Task Activity tab panel and docked bottom note composer.
import { element, formatRelativeTime, renderRichText, taskStatusLabels } from "./ui.js";
import { idempotency, transport } from "./transport.js";

function auditText(content) {
  if (typeof content === "string") return content;
  const type = content?.type;
  if (type === "task_created") return "Task created";
  if (type === "task_status") return `Status: ${taskStatusLabels[content.status] || content.status}${content.text ? ` — ${content.text}` : ""}`;
  if (type === "worker_spawn") return `Worker ${content.worker_id || ""} started`;
  if (type === "worker_done") return `Worker ${content.worker_id || ""} finished`;
  return content?.text || content?.note || type || JSON.stringify(content);
}

export function renderActivityPanel(task, records = []) {
  const host = element("div", "peek-tab-panel");
  if (!records.length) {
    host.append(element("p", "muted", "No activity yet."));
    return host;
  }
  const card = element("div", "card-list");
  for (const record of records) {
    const row = element("div", "audit-row");
    const head = element("div", "audit-head");
    const rel = formatRelativeTime(record.at);
    head.append(element("span", "record-meta", `e${record.seq} · ${record.author || "tearoom"}`));
    if (rel) head.append(element("span", "record-meta", rel));
    const body = element("div", "record-text");
    renderRichText(body, auditText(record.content));
    row.append(head, body);
    card.append(row);
  }
  host.append(card);
  return host;
}

export function renderNoteComposer(task, mutate) {
  const form = element("form", "peek-note-form");
  const note = document.createElement("input");
  note.type = "text";
  note.name = "task_note";
  note.className = "peek-note-input";
  note.setAttribute("aria-label", "Add a note");
  note.placeholder = "Add a note…";
  note.required = true;
  const submit = element("button", "primary peek-note-send", "Send");
  submit.type = "submit";
  submit.disabled = true;
  note.addEventListener("input", () => { submit.disabled = !note.value.trim(); });
  form.append(note, submit);

  let lastText;
  let key;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = note.value.trim();
    if (!text) return;
    if (text !== lastText) key = idempotency("task-note");
    lastText = text;
    submit.disabled = true;
    if (await mutate(() => transport.taskNote({ task: task.id, text, idempotencyKey: key }))) {
      note.value = "";
      lastText = undefined;
    }
    submit.disabled = !note.value.trim();
  });
  return form;
}
