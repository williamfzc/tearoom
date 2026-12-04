// Adjudication of one uncertain delivery: mark delivered, skip, or retry with a second confirmation.
//
// Every action settles this delivery to this Bot and nothing else. It never
// changes the task's progress, and it is separate from replacing the panel.
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function renderDeliveryCard(detail, delivery, { botName, onOpenTerminal, onResolved }) {
  const card = element("div", "delivery-card");
  const title = element("div", "delivery-card-title");
  title.append(
    element("span", "status-dot needs-you"),
    element("strong", "", `Delivery #${delivery.seq} to @${botName} is uncertain`),
  );
  const note = element(
    "p",
    "helper-text",
    delivery.error
      || "The panel disappeared before Tearoom could confirm the Bot received this Record. Nothing was re-sent.",
  );
  const error = element("p", "error");
  error.setAttribute("role", "alert");
  error.hidden = true;

  const settle = async (outcome, confirm = false) => {
    error.hidden = true;
    try {
      await transport.deliveryResolve({
        room: detail.id, seq: delivery.seq, bot: delivery.botId, outcome, confirm,
      });
      await onResolved?.();
    } catch (err) {
      error.textContent = String(err?.message || err);
      error.hidden = false;
    }
  };
  const actions = element("div", "inline-form delivery-actions");
  for (const [label, outcome] of [["Mark delivered", "delivered"], ["Skip", "skip"]]) {
    const btn = Object.assign(element("button", "secondary", label), { type: "button" });
    btn.addEventListener("click", () => settle(outcome));
    actions.append(btn);
  }
  // A retry sends the same Record to the Bot again and may repeat its side
  // effects, so it takes a second, explicit click.
  const retry = Object.assign(element("button", "danger-btn", "Retry"), { type: "button" });
  let armed = false;
  retry.addEventListener("click", async () => {
    if (!armed) {
      armed = true;
      retry.textContent = `Confirm retry to @${botName}`;
      return;
    }
    retry.disabled = true;
    await settle("retry", true);
    retry.disabled = false;
  });
  actions.append(retry);
  const open = Object.assign(element("button", "secondary", "Open terminal"), { type: "button" });
  open.addEventListener("click", () => onOpenTerminal?.());
  const environment = element("div", "inline-form");
  environment.append(open);

  const hint = element(
    "p",
    "helper-text",
    '"Mark delivered" settles this one delivery; it does not deliver the task. Replacing the panel is separate: open the terminal and use Fresh restart.',
  );
  card.append(title, note, actions, hint, environment, error);
  return card;
}
