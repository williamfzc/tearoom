// The drawer's drag-to-resize edge. The width follows the pointer with a soft
// resistance near the conversation column, and the chosen width is remembered
// across reopenings. terminal.js owns the drawer and supplies the callbacks.

export function wireDrawerResize(drawer, handle, onResize) {
  let startX = 0;
  let startWidth = 0;
  let railWidth = 0;
  let moved = false;
  const onMove = (event) => {
    if (!handle.offsetWidth || (!moved && event.clientX === startX)) return;
    moved = true;
    const requested = startWidth + startX - event.clientX;
    const midpoint = (drawer.parentElement.clientWidth - railWidth) / 2;
    const offset = requested - midpoint;
    const release = Math.min(1, Math.max(0, (Math.abs(offset) - 5) / 15));
    const width = `${Math.round(midpoint + offset * release)}px`;
    if (drawer.style.getPropertyValue("--drawer-width") !== width) {
      drawer.style.setProperty("--drawer-width", width);
      onResize();
    }
    const resisted = drawer.getBoundingClientRect().width - requested;
    handle.style.setProperty("--resize-offset", `${5 * Math.tanh(resisted / 24)}px`);
  };
  const onUp = () => {
    handle.classList.remove("dragging");
    handle.style.removeProperty("--resize-offset");
    document.removeEventListener("mousemove", onMove);
    document.removeEventListener("mouseup", onUp);
    if (!moved || !handle.offsetWidth) return;
    const width = `${Math.round(drawer.getBoundingClientRect().width)}px`;
    drawer.style.setProperty("--drawer-width", width);
    try {
      localStorage.setItem("tearoom.drawerWidth", width);
    } catch {
    }
  };
  handle.addEventListener("mousedown", (event) => {
    event.preventDefault();
    moved = false;
    startX = event.clientX;
    startWidth = drawer.getBoundingClientRect().width;
    railWidth = parseFloat(getComputedStyle(drawer).getPropertyValue("--rail-width"));
    handle.classList.add("dragging");
    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
  });
}

// The remembered width applies once per opening; storage may refuse it.
export function restoreDrawerWidth(drawer) {
  try {
    const saved = localStorage.getItem("tearoom.drawerWidth");
    if (/^\d+(\.\d+)?px$/.test(saved)) drawer.style.setProperty("--drawer-width", saved);
  } catch {
  }
}
