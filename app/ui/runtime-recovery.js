// Workspace Settings recovery for the local service and embedded hc core.
import { element } from "./ui.js";
import { transport } from "./src/ipc/transport.ts";

function serviceRunning(status) {
  return status?.running ?? status?.service?.running ?? status?.serviceRunning;
}

function hcStatus(status) {
  const hc = status?.hc;
  return {
    reachable: hc?.reachable ?? status?.hcReachable,
    socket: hc?.socket ?? status?.hcSocket ?? "",
    error: hc?.error || "",
  };
}

export function runtimeRecoverySection({ onRecovered } = {}) {
  const section = element("section", "runtime-recovery");
  section.dataset.runtimeRecovery = "";
  section.append(
    element("h2", "settings-section-title", "Runtime & recovery"),
    element("p", "helper-text", "Inspect the local delivery service and herdr-core terminal runtime. Restarting hc closes its terminals."),
  );

  const grid = element("div", "runtime-status-grid");
  const serviceCard = statusCard("Tearoom service", "service");
  const hcCard = statusCard("herdr-core (hc)", "hc");
  grid.append(serviceCard.card, hcCard.card);
  const lastError = element("p", "runtime-status-error");
  lastError.hidden = true;
  lastError.setAttribute("role", "alert");

  const feedback = element("p", "helper-text settings-feedback");
  feedback.setAttribute("role", "status");
  const actions = element("div", "runtime-actions");
  const refreshButton = actionButton("Check again", "secondary", "refresh-runtime");
  const serviceButton = actionButton("Restart service", "secondary", "restart-service");
  const hcButton = actionButton("Restart hc core", "secondary", "restart-hc");
  const warning = element("span", "runtime-hc-confirm", "Active terminals will close. Confirm to restart hc.");
  warning.hidden = true;
  actions.append(refreshButton, serviceButton, hcButton, warning);
  section.append(grid, lastError, actions, feedback);

  let armed = false;
  let busy = false;
  let refreshing = false;

  function disarm() {
    armed = false;
    hcButton.textContent = "Restart hc core";
    hcButton.classList.remove("danger");
    warning.hidden = true;
  }

  async function refresh() {
    if (refreshing || !section.isConnected) return;
    refreshing = true;
    try {
      const status = await transport.runtimeStatus();
      const running = serviceRunning(status);
      serviceCard.update(running == null ? "Unknown" : running ? "Running" : "Stopped",
        status?.workspace?.root || status?.service?.workspace?.root || "Local user service",
        running === true ? "live" : running === false ? "stopped" : "unknown");
      const hc = hcStatus(status);
      hcCard.update(hc.reachable == null ? "Unknown" : hc.reachable ? "Reachable" : "Unreachable",
        hc.socket || "hc socket unavailable", hc.reachable === true ? "live" : hc.reachable === false ? "stopped" : "unknown");
      const error = status?.last_error || status?.lastError || status?.workspace?.error || hc.error;
      lastError.textContent = error ? String(error) : "";
      lastError.hidden = !error;
    } catch (error) {
      serviceCard.update("Unavailable", String(error?.message || error), "stopped");
      hcCard.update("Unknown", "status request failed", "unknown");
    } finally {
      refreshing = false;
    }
  }

  async function operate(operation, success) {
    if (busy) return;
    busy = true;
    feedback.textContent = "";
    actions.querySelectorAll("button").forEach((button) => { button.disabled = true; });
    try {
      await operation();
      feedback.textContent = success;
      disarm();
      await refresh();
      await onRecovered?.();
    } catch (error) {
      feedback.textContent = String(error?.message || error);
    } finally {
      busy = false;
      actions.querySelectorAll("button").forEach((button) => { button.disabled = false; });
    }
  }

  refreshButton.addEventListener("click", () => void refresh());
  serviceButton.addEventListener("click", () => void operate(
    () => transport.serviceRestart(), "Tearoom service restarted.",
  ));
  hcButton.addEventListener("click", () => {
    if (!armed) {
      armed = true;
      hcButton.textContent = "Confirm restart hc core";
      hcButton.classList.add("danger");
      warning.hidden = false;
      return;
    }
    void operate(() => transport.hcRestart({ confirm: true }),
      "hc core restarted. Bot sessions will start again on their next delivery.");
  });

  void refresh();
  const timer = setInterval(() => {
    if (!section.isConnected) { clearInterval(timer); return; }
    void refresh();
  }, 5000);
  return section;
}

function actionButton(text, className, action) {
  const button = element("button", className, text);
  button.type = "button";
  button.dataset.action = action;
  return button;
}

function statusCard(label, name) {
  const card = element("div", "runtime-status-card");
  card.dataset.runtime = name;
  const line = element("span", "runtime-status-line");
  const dot = element("span", "status-dot unknown");
  const state = element("strong", "", "Checking…");
  const detail = element("span", "runtime-status-detail", "");
  line.append(dot, state);
  card.append(element("span", "settings-label", label), line, detail);
  return {
    card,
    update(text, detailText, tone) {
      state.textContent = text;
      detail.textContent = detailText;
      detail.title = detailText;
      dot.className = `status-dot ${tone}`;
      card.dataset.state = tone;
    },
  };
}
