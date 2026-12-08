// Workspace splitters: bounded, remembered widths for navigation and Task detail.
const app = document.getElementById("app");
const stage = app.querySelector(".workspace-stage");

function bind(handleId, paneId, property, min, limit, direction, container) {
  const handle = document.getElementById(handleId);
  const pane = document.getElementById(paneId);
  const key = `tearoom.${paneId}.width`;
  const width = () => Math.round(pane.getBoundingClientRect().width);
  const max = () => Math.max(min, limit(container.clientWidth));
  let drag;

  try {
    const saved = Number(localStorage.getItem(key));
    if (Number.isFinite(saved) && saved >= min) app.style.setProperty(property, `${saved}px`);
  } catch { /* Resizing is still available without storage. */ }

  function update(value) {
    const size = Math.min(max(), Math.max(min, Math.round(value)));
    app.style.setProperty(property, `${size}px`);
  }
  function remember() {
    try { localStorage.setItem(key, String(width())); } catch { /* Preference only. */ }
  }
  const observer = new ResizeObserver(() => {
    if (!handle.offsetWidth) return;
    handle.setAttribute("aria-valuemin", min);
    handle.setAttribute("aria-valuemax", max());
    handle.setAttribute("aria-valuenow", width());
  });
  observer.observe(container);
  observer.observe(pane);

  handle.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    drag = { id: event.pointerId, x: event.clientX, width: width() };
    handle.setPointerCapture(drag.id);
    handle.classList.add("dragging");
  });
  handle.addEventListener("pointermove", (event) => {
    if (event.pointerId === drag?.id) update(drag.width + (event.clientX - drag.x) * direction);
  });
  handle.addEventListener("lostpointercapture", () => {
    drag = undefined;
    handle.classList.remove("dragging");
    if (handle.offsetWidth) remember();
  });
  handle.addEventListener("keydown", (event) => {
    const values = {
      ArrowLeft: width() - 24 * direction, ArrowRight: width() + 24 * direction,
      Home: min, End: max(),
    };
    if (!Object.hasOwn(values, event.key)) return;
    event.preventDefault();
    update(values[event.key]);
    remember();
  });
}

bind("rail-resize", "workspace-rail", "--rail-preference", 164, (width) => Math.min(320, Math.floor(width * .3)), 1, app);
bind("peek-resize", "side-peek", "--peek-preference", 350, (width) => Math.min(660, width - 317), -1, stage);
