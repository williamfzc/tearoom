// Project Room creation form (top-level management Room with roster and optional coordinator).
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function renderProjectComposer(container, snapshot, { onCancel, onCreated }) {
  const head = element("header", "room-head");
  head.append(element("h1", "room-title", "New Project Room"));
  const scroll = element("div", "view-scroll");
  const inner = element("div", "view-inner");
  const form = element("form", "panel-box");
  form.autocomplete = "off";
  const titleIn = Object.assign(document.createElement("input"), {
    className: "text-input", placeholder: "Project name (e.g. Tearoom, Release v0.5)…",
  });
  const selected = new Set([snapshot.bots[0].id]);
  let coordinator = snapshot.bots[0].id;
  const rosterRow = element("div", "chip-row");
  const coordRow = element("div", "chip-row");

  const syncChips = () => {
    rosterRow.replaceChildren(...snapshot.bots.map((b) => {
      const on = selected.has(b.id);
      const pill = element("button", "toggle-pill", `@${b.name}`);
      pill.type = "button";
      pill.setAttribute("aria-pressed", String(on));
      pill.addEventListener("click", () => {
        if (on && selected.size > 1) { selected.delete(b.id); if (coordinator === b.id) coordinator = ""; }
        else selected.add(b.id);
        syncChips();
      });
      return pill;
    }));
    const staff = snapshot.bots.filter((b) => selected.has(b.id));
    coordRow.replaceChildren(
      ...["", ...staff.map((b) => b.id)].map((id) => {
        const label = id ? `@${staff.find((b) => b.id === id).name}` : "None";
        const btn = element("button", "toggle-pill", label);
        btn.type = "button";
        btn.setAttribute("aria-pressed", String(coordinator === id));
        btn.addEventListener("click", () => { coordinator = id; syncChips(); });
        return btn;
      }),
    );
  };
  syncChips();

  const errEl = element("p", "error");
  errEl.hidden = true;
  const createBtn = element("button", "primary", "Create Project");
  createBtn.type = "submit";
  const cancelBtn = element("button", "secondary", "Cancel");
  cancelBtn.type = "button";
  cancelBtn.addEventListener("click", () => onCancel?.());
  const actions = element("div", "inline-form");
  actions.append(createBtn, cancelBtn);

  form.append(
    element("span", "field-label", "Project title"), titleIn,
    element("span", "field-label", "Roster (select at least one Bot)"), rosterRow,
    element("span", "field-label", "Coordinator (optional — wakes when child tasks finish)"), coordRow,
    errEl, actions,
  );
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    errEl.hidden = true;
    try {
      const created = await transport.roomCreate({
        title: titleIn.value.trim(), parent: null, bots: [...selected],
        coordinator: coordinator || null, note: null, assignText: null, idempotencyKey: null,
      });
      await onCreated?.(created.id);
    } catch (err) { errEl.textContent = String(err?.message || err); errEl.hidden = false; }
  });
  inner.append(form);
  scroll.append(inner);
  container.replaceChildren(head, scroll);
  titleIn.focus();
}
