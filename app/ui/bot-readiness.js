// Agent compatibility hint, one-click `herdr-core` quiet template opt-in, and
// live `agent_probe` test control for the Bot create/edit modal.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

const READINESS_HINT = {
  osc7501: "OSC 7501 status reporting supported.",
  plugin: "Supports OSC 7501 via plugin (run `tearoom skill --opencode-plugin` or `--pi-extension`).",
  hc_quiet: "herdr-core template ready (quiet readiness).",
  hc_osc7501: "herdr-core template ready (OSC 7501).",
  quiet_opt_in: "No built-in OSC 7501 detected; enable an hc quiet template for automatic knocks.",
};

export function templateNameFor(agent, argv = []) {
  if (agent?.templateName) return agent.templateName;
  if (agent?.id && !agent.id.startsWith("template:")) return agent.id;
  const raw = String(argv[0] || "").split(/[\\/]/).pop().replace(/\.exe$/i, "");
  return raw.replace(/[^A-Za-z0-9._-]/g, "-").replace(/^-+|-+$/g, "") || "custom-agent";
}

export function createReadinessControls(cmdInput) {
  const wrap = element("div", "bot-readiness");
  const hint = element("span", "helper-text");
  hint.hidden = true;

  const optRow = document.createElement("label");
  optRow.className = "bot-quiet-opt";
  optRow.hidden = true;
  const optBox = Object.assign(document.createElement("input"), {
    type: "checkbox",
    name: "bot_hc_quiet_template",
  });
  const optLabel = element("span", "");
  optRow.append(optBox, optLabel);

  const probeRow = element("div", "bot-probe-row");
  const probeBtn = element("button", "secondary", "Test readiness");
  probeBtn.type = "button";
  const probeOut = element("span", "helper-text");
  probeOut.setAttribute("role", "status");
  probeRow.append(probeBtn, probeOut);

  probeBtn.addEventListener("click", async () => {
    let argv;
    try { argv = parseCommandArgv(cmdInput.value); } catch (err) {
      probeOut.textContent = String(err?.message || err);
      return;
    }
    if (!argv.length) {
      probeOut.textContent = "Enter a launch command first.";
      return;
    }
    probeBtn.disabled = true;
    probeOut.textContent = "Probing via herdr-core…";
    try {
      const res = await transport.agentProbe({ command: argv, timeoutSecs: 4 });
      probeOut.textContent = res?.recommendation || (res?.botReady ? "Ready for Bot knocks." : "Not Bot-ready.");
    } catch (err) {
      probeOut.textContent = String(err?.message || err);
    } finally {
      probeBtn.disabled = false;
    }
  });

  wrap.append(hint, optRow);

  const update = (agent, mode) => {
    probeOut.textContent = "";
    const tier = agent?.readiness || (agent ? "" : "quiet_opt_in");
    hint.textContent = READINESS_HINT[tier] || "";
    hint.hidden = !hint.textContent;

    const needsOptIn = mode === "create" && (!agent || tier === "quiet_opt_in") && !agent?.hasTemplate;
    optRow.hidden = !needsOptIn;
    if (needsOptIn) {
      const name = templateNameFor(agent, safeArgv(cmdInput.value));
      optLabel.textContent = `Save hc quiet template (~/.config/herdr-core/templates/${name}.md)`;
      optBox.checked = Boolean(agent && tier === "quiet_opt_in");
    } else {
      optBox.checked = false;
    }
  };

  const prepareSubmitCommand = async (agent, command) => {
    if (optRow.hidden || !optBox.checked) return command;
    const name = templateNameFor(agent, command);
    const line = formatCommandArgv(command);
    await transport.hcTemplateSave({
      name,
      command: line,
      description: agent?.name ? `${agent.name} (quiet readiness)` : "Custom CLI (quiet readiness)",
      readyQuiet: true,
    });
    return [name];
  };

  return { wrap, probeRow, update, prepareSubmitCommand };
}

function safeArgv(raw) {
  try { return parseCommandArgv(raw); } catch { return []; }
}
