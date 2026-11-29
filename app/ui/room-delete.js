// Destructive Room removal at the app boundary: a two-step confirm whose
// guards live entirely in the tearoom CLI, like sends. The first click runs
// the CLI's guards unarmed and reads its confirmation sentence (the record
// count); the second deletes. The webview confirm replaces the CLI's
// --confirm repeat, never its guards, so both clicks re-check the world.
// Desktop only — the LAN face carries no destructive endpoint.

const DISARM_AFTER_MS = 8000;

export function initRoomDelete(button, transport, { status, onDeleted }) {
  if (!transport.capabilities.remove) {
    button.remove();
    return { target() {} };
  }
  let target = null;
  let armed = null;
  let busy = false;
  const render = () => {
    button.hidden = !target;
    button.textContent = armed
      ? `Confirm — ${armed.count} record${armed.count === "1" ? "" : "s"}`
      : "Delete";
    button.classList.toggle("armed", Boolean(armed));
    button.title = armed ? armed.reason : "Delete this room and its history";
    button.setAttribute("aria-label", armed
      ? "Confirm deleting this room and its history"
      : "Delete this room and its history");
  };
  const disarm = () => {
    if (armed) clearTimeout(armed.timer);
    armed = null;
    render();
  };
  const remove = async () => {
    if (busy || !target) return;
    busy = true;
    const { root, id } = target;
    try {
      await transport.deleteRoom({ root, room: id, confirm: Boolean(armed) });
      disarm();
      onDeleted();
    } catch (error) {
      const match = String(error).match(/removes its (\d+) record/);
      if (armed || !match) {
        disarm();
        button.closest("details.overflow")?.removeAttribute("open");
        status(String(error));
        return;
      }
      // Guards passed; the CLI is asking for --confirm and told us the cost.
      armed = {
        count: match[1],
        reason: String(error),
        timer: setTimeout(disarm, DISARM_AFTER_MS),
      };
      render();
      button.focus();
    } finally {
      busy = false;
    }
  };
  button.addEventListener("click", (event) => {
    if (!target || busy) return;
    if (!armed) event.keepMenu = true;
    remove();
  });
  document.addEventListener("keydown", (event) => {
    if (armed && event.key === "Escape") disarm();
  });
  button.closest("details.overflow")?.addEventListener("toggle", (event) => {
    if (!event.currentTarget.open) disarm();
  });
  render();
  return {
    target(next) {
      target = next;
      disarm();
    },
  };
}
