// Inline Room Participants & Coordinator editor shared by Task and Project Rooms.
import { transport } from "./transport.js";
import { cliBadgeNode, element } from "./ui.js";

export function renderParticipantsPanel(detail, allBots, { allowCoordinator = false, onChanged, onClose }) {
  const panel = element("div", "panel-box");
  const rosterSet = new Set((detail.roster || []).map((b) => b.id));
  let selectedCoordinator = detail.coordinator || "";
  const errEl = element("p", "error");
  errEl.hidden = true;

  const head = element("div", "section-bar");
  head.style.paddingTop = "0";
  head.append(element("strong", "", "Participants"));
  const closeBtn = element("button", "secondary", "Done");
  closeBtn.type = "button";
  closeBtn.addEventListener("click", () => onClose?.());
  head.append(closeBtn);
  panel.append(head);

  const hint = element("p", "helper-text", "Every Room keeps at least one Bot. Adding a Bot wakes nobody until addressed with @.");
  const botRow = element("div", "chip-row");
  for (const bot of allBots || []) {
    const inRoom = rosterSet.has(bot.id);
    const pill = element("button", "toggle-pill");
    pill.type = "button";
    pill.setAttribute("aria-pressed", String(inRoom));
    pill.append(element("span", "", inRoom ? `✓ ${bot.name}` : `+ ${bot.name}`));
    const badge = cliBadgeNode(bot.cliBadge);
    if (badge) pill.append(badge);
    if (inRoom && rosterSet.size === 1) {
      pill.title = "Every Room needs at least one Bot";
    }
    pill.addEventListener("click", async () => {
      errEl.hidden = true;
      try {
        await transport.roomUpdate({
          room: detail.id,
          addBots: inRoom ? [] : [bot.id],
          removeBots: inRoom ? [bot.id] : [],
        });
        await onChanged?.();
      } catch (err) {
        errEl.textContent = String(err?.message || err);
        errEl.hidden = false;
      }
    });
    botRow.append(pill);
  }
  panel.append(hint, botRow);

  if (allowCoordinator && (detail.roster || []).length) {
    const coordLabel = element("span", "field-label", "Coordinator (wakes on child task Delivered / Reopened)");
    const coordRow = element("div", "chip-row");
    const noneBtn = element("button", "toggle-pill", "None");
    noneBtn.type = "button";
    noneBtn.setAttribute("aria-pressed", String(!selectedCoordinator));
    noneBtn.addEventListener("click", async () => {
      errEl.hidden = true;
      try {
        await transport.roomUpdate({ room: detail.id, coordinator: "" });
        await onChanged?.();
      } catch (err) {
        errEl.textContent = String(err?.message || err);
        errEl.hidden = false;
      }
    });
    coordRow.append(noneBtn);
    for (const member of detail.roster || []) {
      const btn = element("button", "toggle-pill", `@${member.name}`);
      btn.type = "button";
      btn.setAttribute("aria-pressed", String(selectedCoordinator === member.id));
      btn.addEventListener("click", async () => {
        errEl.hidden = true;
        try {
          await transport.roomUpdate({ room: detail.id, coordinator: member.id });
          await onChanged?.();
        } catch (err) {
          errEl.textContent = String(err?.message || err);
          errEl.hidden = false;
        }
      });
      coordRow.append(btn);
    }
    panel.append(coordLabel, coordRow);
  }

  panel.append(errEl);
  return panel;
}
