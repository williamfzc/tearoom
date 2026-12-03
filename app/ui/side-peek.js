// Layer-1 floating Side Peek (slide-over sheet) for rapid Task inspection and on-demand Bot Memory & Config.
import { createRoomView } from "./room-view.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function createSidePeek(els, handlers) {
  let mode = null; // null | "room" | "custom"
  let activeTaskId = null;
  let customKey = null;

  const peekRoom = createRoomView(els.roomSlot, {
    peekMode: true,
    onOpenProject: (id) => { close(); handlers.onOpenProject?.(id); },
    onOpenRoom: (id) => openTask(id, handlers.getSnapshot?.()),
    onExpandRoom: (id) => { close(); handlers.onExpandRoom?.(id); },
    onClosePeek: () => close(),
    onOpenTerminal: (roomId, botId, roster) => handlers.onOpenTerminal?.(roomId, botId, roster),
    onDuplicateTask: (detail, records) => { close(); handlers.onDuplicateTask?.(detail, records); },
    onSend: (roomId, payload) => handlers.onSend?.(roomId, payload),
    onRefresh: () => handlers.onRefresh?.(),
  });

  function show() {
    els.aside.hidden = false;
    els.roomSlot.hidden = mode !== "room";
    els.customSlot.hidden = mode !== "custom";
    handlers.onChange?.(activeTaskId);
  }

  function close() {
    if (!mode && els.aside.hidden) return;
    mode = null;
    activeTaskId = null;
    customKey = null;
    els.aside.hidden = true;
    els.roomSlot.hidden = true;
    els.customSlot.hidden = true;
    handlers.onChange?.(null);
  }

  async function openTask(roomId, snapshot) {
    if (!roomId || !snapshot) return;
    mode = "room";
    activeTaskId = roomId;
    customKey = null;
    show();
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: roomId }),
      transport.roomRecords({ room: roomId, after: 0 }),
    ]);
    if (mode !== "room" || activeTaskId !== roomId) return;
    peekRoom.render(detail, recRes?.records || [], snapshot);
  }

  async function openCustom(key, title, renderBody) {
    mode = "custom";
    activeTaskId = null;
    customKey = key;
    const head = element("div", "peek-head");
    head.append(element("strong", "", title));
    const closeBtn = element("button", "peek-icon-btn", "×");
    closeBtn.type = "button";
    closeBtn.setAttribute("aria-label", `Close ${title}`);
    closeBtn.addEventListener("click", () => close());
    head.append(closeBtn);

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    scroll.append(inner);
    els.customSlot.replaceChildren(head, scroll);
    show();
    await renderBody(inner);
  }

  async function refresh(snapshot) {
    if (mode === "room" && activeTaskId && snapshot) {
      const exists = snapshot.projects?.some((p) => p.active.concat(p.history).some((t) => t.id === activeTaskId));
      if (!exists) { close(); return; }
      const [detail, recRes] = await Promise.all([
        transport.roomDetail({ room: activeTaskId }),
        transport.roomRecords({ room: activeTaskId, after: 0 }),
      ]);
      if (mode === "room" && activeTaskId === detail.id) {
        peekRoom.render(detail, recRes?.records || [], snapshot);
      }
    }
  }

  async function poll(snapshot) {
    if (mode !== "room" || !activeTaskId || peekRoom.currentId() !== activeTaskId) return;
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: activeTaskId }),
      transport.roomRecords({ room: activeTaskId, after: peekRoom.lastAfter() }),
    ]);
    if (recRes?.records?.length && mode === "room" && activeTaskId === detail.id) {
      peekRoom.appendRecords(recRes.records, detail, snapshot.bots);
    }
  }

  return {
    openTask,
    openCustom,
    refresh,
    poll,
    close,
    isOpen: () => !els.aside.hidden,
    mode: () => mode,
    currentTaskId: () => activeTaskId,
    customKey: () => customKey,
  };
}
