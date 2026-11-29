// The desktop action that records a task Room's acceptance or reopening.

export function initRoomProgress(transport, current, author, onSaved) {
  if (transport.kind !== "desktop") return () => {};
  const button = document.getElementById("room-progress-action");
  const stage = document.getElementById("room-stage");
  const dialog = document.getElementById("room-progress");
  const form = document.getElementById("room-progress-form");
  const note = form.elements.namedItem("note");
  const cancel = form.elements.namedItem("cancel");
  const save = form.elements.namedItem("save");
  const error = form.querySelector(".error");
  let target;

  function refresh() {
    const progress = current()?.progress;
    const label = { todo: "To do", in_progress: "In progress", delivered: "Delivered" }[progress];
    const actionable = ["in_progress", "delivered"].includes(progress);
    stage.hidden = !label;
    stage.textContent = label || "";
    stage.dataset.stage = progress || "";
    stage.disabled = !actionable;
    stage.title = progress === "delivered" ? "Reopen" : progress === "in_progress" ? "Mark delivered" : "";
    stage.setAttribute("aria-label", label ? `Stage: ${label}` : "");
    button.hidden = !actionable;
    button.textContent = progress === "delivered" ? "Reopen" : "Mark delivered";
  }

  function openDialog() {
    const room = current();
    if (!room || button.hidden) return;
    target = { root: room.root, room: room.id, roomProgress: room.progress === "delivered" ? "reopened" : "delivered" };
    document.getElementById("room-progress-title").textContent = button.textContent;
    document.getElementById("room-progress-label").textContent = room.progress === "delivered" ? "Reason" : "Delivery evidence";
    form.reset();
    note.placeholder = room.progress === "delivered"
      ? "What still needs to be done or checked?"
      : "What proved the work is done? (e.g., checks passed, commit, summary)";
    error.hidden = true;
    dialog.showModal();
  }
  button.addEventListener("click", openDialog);
  stage.addEventListener("click", openDialog);

  cancel.addEventListener("click", () => dialog.close());
  note.addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") { event.preventDefault(); form.requestSubmit(); }
  });
  dialog.addEventListener("cancel", (event) => {
    if (save.disabled) event.preventDefault();
  });
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = note.value.trim();
    if (!text || save.disabled) return;
    save.disabled = cancel.disabled = true;
    error.hidden = true;
    try {
      await transport.send({ ...target, text, to: [], author: author() });
      dialog.close();
      await onSaved();
    } catch (failure) {
      error.textContent = String(failure);
      error.hidden = false;
    } finally {
      save.disabled = cancel.disabled = false;
    }
  });
  return refresh;
}
