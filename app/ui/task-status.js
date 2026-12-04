// Task status controls: the stage menu (delivered, waiting, cancel, reopen) and its reason prompts.
import { transport } from "./transport.js";
import { element, stageLabel } from "./ui.js";

const DEFAULT_TEXT = {
  delivered: "Marked delivered from desktop.",
  waiting: "Marked waiting from desktop.",
  reopened: "Reopened from desktop.",
};

/// Record one `room_progress` transition from the desktop, then refresh.
export async function recordStage(detail, progress, reason, onDone, onError) {
  try {
    await transport.sendMessage({
      room: detail.id,
      text: reason || DEFAULT_TEXT[progress],
      to: [],
      author: null,
      replyTo: null,
      progress,
      idempotencyKey: null,
    });
    await onDone?.();
  } catch (err) {
    onError?.(String(err?.message || err));
  }
}

/// `choose(stage)` is called with the stage the owner picked; `waiting` and
/// `cancel` go on to a reason prompt, `delivered` and `reopened` record at once.
export function buildStatusMenu(detail, choose) {
  const details = element("details", "overflow status-menu");
  const summary = Object.assign(document.createElement("summary"), { className: "status-trigger" });
  summary.dataset.stage = detail.progress || "todo";
  summary.setAttribute("aria-label", "Change task status");
  summary.append(
    element("span", `status-dot ${(detail.progress || "todo").replace("_", "-")}`),
    element("span", "", stageLabel(detail.progress, detail.waitingOn)),
    element("span", "status-caret", "▾"),
  );
  const menu = element("div", "overflow-items status-items");
  const addOpt = (label, stage, cls = "") => {
    const b = Object.assign(element("button", cls, label), { type: "button" });
    b.addEventListener("click", () => { details.open = false; choose(stage); });
    menu.append(b);
  };
  const closed = detail.progress === "delivered" || detail.progress === "canceled";
  if (closed) addOpt("↺ Reopen task", "reopened");
  else {
    addOpt("✓ Mark delivered", "delivered");
    addOpt("◷ Mark waiting…", "waiting");
    addOpt("⊘ Cancel task…", "cancel", "danger-item");
  }
  details.append(summary, menu);
  return details;
}

/// Reason prompt for `waiting` and `cancel`; `reopened` and `delivered` record at once.
/// The caller owns `draft` so a poll-driven re-render cannot discard typed text.
export function buildStagePrompt(mode, { onSubmit, onBack, draft = "", onDraft }) {
  const isCancel = mode === "cancel";
  const box = element("form", "panel-box");
  const reasonIn = Object.assign(document.createElement("input"), {
    className: "text-input",
    placeholder: isCancel ? "Why is this task being canceled?" : "What external condition is this waiting on?",
    value: draft,
  });
  reasonIn.addEventListener("input", () => onDraft?.(reasonIn.value));
  const save = Object.assign(
    element("button", isCancel ? "danger-btn" : "primary", isCancel ? "Confirm cancel task" : "Mark waiting"),
    { type: "submit" },
  );
  const back = Object.assign(element("button", "secondary", "Back"), { type: "button" });
  back.addEventListener("click", onBack);
  const row = element("div", "inline-form");
  row.append(save, back);
  box.append(element("span", "field-label", isCancel ? "Cancel reason" : "Waiting reason"), reasonIn, row);
  box.addEventListener("submit", (e) => {
    e.preventDefault();
    onSubmit(reasonIn.value.trim() || (isCancel ? "Canceled from desktop." : ""));
  });
  return box;
}
