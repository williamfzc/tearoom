// Task activity fold: readable audit lines and the owner's note composer.
import { element, fold, taskStatusLabels } from "./ui.js";
import { idempotency, transport } from "./transport.js";

// Runtime Record types read as one line of prose; free text stays as written.
function auditText(content) {
  if (typeof content === "string") return content;
  const type = content?.type;
  if (type === "task_created") return "Task created";
  if (type === "task_status") return `Status: ${taskStatusLabels[content.status] || content.status}${content.text ? ` — ${content.text}` : ""}`;
  if (type === "worker_spawn") return `Worker ${content.worker_id || ""} started`;
  if (type === "worker_done") return `Worker ${content.worker_id || ""} finished`;
  return content?.text || content?.note || type || JSON.stringify(content);
}

export function renderActivity(task, records = [], mutate) {
  const foldHost = fold("Activity", records.length, false);
  const host = element("div", "fold-body");
  for (const record of records) {
    const row = element("div", "audit-row");
    row.append(element("span", "record-meta", `e${record.seq} · ${record.author || "tearoom"}`),
      element("p", "record-text", auditText(record.content)));
    host.append(row);
  }
  const form = element("form", "worker-form");
  const note = document.createElement("textarea");
  note.name = "task_note";
  note.setAttribute("aria-label", "Add a Task note");
  note.placeholder = "Add a Task note";
  note.required = true;
  const submit = element("button", "secondary", "Add note");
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
    submit.disabled = false;
  });
  host.append(form);
  foldHost.append(host);
  return foldHost;
}
