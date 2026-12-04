// Task Room actions menu (⋯): latest handoff, duplicate as sibling task, copy link, files, and guarded delete.
import { transport } from "./transport.js";
import { copyText, element } from "./ui.js";

export function buildRoomMenu(detail, records, { peekMode, onParticipants, onJump, onDuplicate, onCopied, onError, onDeleted }) {
  const details = element("details", "overflow");
  const summary = Object.assign(document.createElement("summary"), { textContent: "⋯" });
  summary.setAttribute("aria-label", "Room actions");
  const menu = element("div", "overflow-items");
  const addItem = (label, fn) => {
    const b = Object.assign(element("button", "", label), { type: "button" });
    b.addEventListener("click", async () => { details.open = false; await fn(); });
    menu.append(b);
  };
  if (peekMode) addItem("Participants…", onParticipants);
  // The latest handoff is a real Record, never a recipient of one.
  if (detail.deliverySeq) addItem("Latest handoff", () => onJump?.(detail.deliverySeq));
  addItem("Duplicate as sibling task", () => onDuplicate?.(detail, records));
  addItem("Copy room link", async () => { await copyText(detail.copyLink || ""); onCopied?.(); });
  addItem("Open Room files", () => transport.roomFilesOpen({ room: detail.id }));
  let armedDelete = false;
  const delBtn = Object.assign(element("button", "danger-item", "Delete task Room"), { type: "button" });
  delBtn.addEventListener("click", async () => {
    if (!armedDelete) { armedDelete = true; delBtn.textContent = "Confirm delete"; return; }
    details.open = false;
    try { await transport.roomDelete({ room: detail.id, confirm: true }); onDeleted?.(); }
    catch (e) { onError?.(String(e?.message || e)); }
  });
  menu.append(delBtn);
  details.append(summary, menu);
  return details;
}
