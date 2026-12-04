// Layer-1 floating Side Peek (slide-over sheet) for rapid Task inspection.
import { createRoomView } from "./room-view.js";
import { transport } from "./transport.js";

export function createSidePeek(els, handlers) {
  let activeTaskId = null;

  const peekRoom = createRoomView(els.roomSlot, {
    peekMode: true,
    onOpenProject: (id) => { close(); handlers.onOpenProject?.(id); },
    onOpenRoom: (id, opts) => (opts?.seq ? openRecord(id, opts.seq) : openTask(id, handlers.getSnapshot?.())),
    onOpenRecord: (id, seq) => openRecord(id, seq),
    onExpandRoom: (id) => { close(); handlers.onExpandRoom?.(id); },
    onClosePeek: () => close(),
    onOpenTerminal: (roomId, botId, roster) => handlers.onOpenTerminal?.(roomId, botId, roster),
    onDuplicateTask: (detail, records) => { close(); handlers.onDuplicateTask?.(detail, records); },
    onSend: (roomId, payload) => handlers.onSend?.(roomId, payload),
    onRefresh: () => handlers.onRefresh?.(),
  });

  function show() {
    els.aside.hidden = false;
    els.roomSlot.hidden = false;
    handlers.onChange?.(activeTaskId);
  }

  function close() {
    if (els.aside.hidden) return;
    activeTaskId = null;
    els.aside.hidden = true;
    els.roomSlot.hidden = true;
    handlers.onChange?.(null);
  }

  async function openTask(roomId, snapshot) {
    if (!roomId || !snapshot) return;
    activeTaskId = roomId;
    show();
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: roomId }),
      transport.roomRecords({ room: roomId, after: 0 }),
    ]);
    if (activeTaskId !== roomId) return;
    peekRoom.render(detail, recRes?.records || [], snapshot);
  }

  /// Open a task on one of its Records, e.g. the Record behind a child event.
  async function openRecord(roomId, seq) {
    await openTask(roomId, handlers.getSnapshot?.());
    if (activeTaskId === roomId) peekRoom.flash(seq);
  }

  async function refresh(snapshot) {
    if (activeTaskId && snapshot) {
      const exists = snapshot.projects?.some((p) => p.active.concat(p.history).some((t) => t.id === activeTaskId));
      if (!exists) { close(); return; }
      const [detail, recRes] = await Promise.all([
        transport.roomDetail({ room: activeTaskId }),
        transport.roomRecords({ room: activeTaskId, after: 0 }),
      ]);
      if (activeTaskId === detail.id) {
        peekRoom.render(detail, recRes?.records || [], snapshot);
      }
    }
  }

  async function poll(snapshot) {
    if (!activeTaskId || peekRoom.currentId() !== activeTaskId) return;
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: activeTaskId }),
      transport.roomRecords({ room: activeTaskId, after: peekRoom.lastAfter() }),
    ]);
    if (activeTaskId === detail.id) peekRoom.appendRecords(recRes?.records || [], detail, snapshot.bots);
  }

  return {
    openTask,
    refresh,
    poll,
    close,
    isOpen: () => !els.aside.hidden,
    currentTaskId: () => activeTaskId,
  };
}
