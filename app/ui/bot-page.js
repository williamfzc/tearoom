// Bot Direct Chat workspace and decoupled Bot Settings modal (Agent, Model, Role, Delete).
import { renderBotForm, summarizeBot } from "./bot-form.js";
import { botLiveState, statePill } from "./live-state.js";
import { renderProjectThread } from "./project-thread.js";
import { transport } from "./transport.js";
import { element, icon } from "./ui.js";

let cachedAgents = null;
const recoveryFeedback = new Map();
const recoveryTimers = new Map();

function button(text, classes = "secondary", action = null) {
  const btn = element("button", classes, text);
  btn.type = "button";
  if (action) btn.addEventListener("click", action);
  return btn;
}

export function renderBotPage(bot, directProject, options) {
  const {
    records = [], tasks = [], agents = [], onTask, onTerminal, onWakeTerminal,
    onRefresh, onError, onOpenSettings, onAddBot,
  } = options;
  if (agents.length) cachedAgents = agents;
  const page = element("section", "f6-canvas project-workspace is-thread bot-direct-page");

  if (!bot) {
    const head = element("header", "f6-head");
  head.setAttribute("data-tauri-drag-region", "deep");
    head.append(element("div", "f6-head-left", ""), element("div", "head-actions"));
    page.append(head);
    const empty = element("div", "empty-panel");
    empty.append(
      element("p", "muted", "No bots yet. Create a Bot to connect an Agent CLI."),
      button("+ New Bot", "primary", () => onAddBot?.()),
    );
    page.append(empty);
    return page;
  }

  const head = element("header", "f6-head");
  head.setAttribute("data-tauri-drag-region", "deep");
  const left = element("div", "f6-head-left");
  const live = botLiveState(bot, directProject?.botSessions?.[0]);
  left.append(
    element("h1", "room-title", bot.name),
    statePill(live.tone, live.label, { title: live.detail || live.label }),
    element("span", "bot-model-badge", summarizeBot(bot, cachedAgents || agents)),
  );
  const actions = element("div", "head-actions");
  if (bot.directProjectId) {
    const term = button(">_ Terminal", "secondary", () => onTerminal?.(bot.directProjectId, bot.id, bot.name));
    actions.append(term);
  }
  const settings = button("Settings", "secondary", () => onOpenSettings?.(bot));
  actions.append(settings);
  if (bot.directProjectId) {
    actions.append(botRecoveryMenu(bot, bot.directProjectId, { onRefresh, onError }));
  }
  const feedback = recoveryFeedback.get(bot.id);
  if (feedback) {
    const status = element("span", "bot-recovery-feedback", feedback);
    status.dataset.botFeedback = bot.id;
    status.setAttribute("role", "status");
    actions.append(status);
  }
  head.append(left, actions);
  page.append(head);

  const syntheticProject = directProject || {
    id: bot.directProjectId,
    title: bot.name,
    bots: [bot.id],
    botSessions: [],
    openAsks: [],
    openWakes: [],
  };
  page.append(renderProjectThread(syntheticProject, records, {
    bots: [bot],
    tasks,
    onTask,
    onTerminal,
    onWakeTerminal,
    onRefresh,
    onError,
  }));
  return page;
}

function botRecoveryMenu(bot, project, { onRefresh, onError }) {
  const menu = element("details", "menu");
  const summary = Object.assign(element("summary", "icon-button"), { title: "Bot recovery" });
  summary.setAttribute("aria-label", "Bot recovery menu");
  summary.append(icon("more", 16));
  const panel = element("div", "menu-panel");
  const item = (label, action, name) => {
    const node = button(label, "menu-item", action);
    node.dataset.action = name;
    panel.append(node);
    return node;
  };
  const run = async (operation, message) => {
    menu.open = false;
    onError?.(null);
    try {
      await operation();
      recoveryFeedback.set(bot.id, message);
      clearTimeout(recoveryTimers.get(bot.id));
      recoveryTimers.set(bot.id, setTimeout(() => {
        recoveryFeedback.delete(bot.id);
        for (const node of document.querySelectorAll("[data-bot-feedback]")) {
          if (node.dataset.botFeedback === bot.id) node.remove();
        }
      }, 5000));
      await onRefresh?.();
    } catch (error) {
      onError?.(error);
    }
  };
  item("New session", () => run(() => transport.projectNewSession({
    project, bot: bot.id, confirm: true,
  }), "New session started"), "new-session");
  item("Restart Bot session", () => run(() => transport.projectRestart({
    project, bot: bot.id, confirm: true,
  }), "Bot session restarted"), "restart-bot");
  item("Retry / reset delivery", () => run(() => transport.resetKnock({
    project, bot: bot.id,
  }), "Delivery retry reset"), "reset-delivery");
  menu.append(summary, panel);
  return menu;
}

export async function renderBotSettingsModal(container, bot, { onSaved, onDeleted, onCancel }) {
  const card = element("div", "panel-box bot-settings-modal");
  const head = element("div", "modal-head");
  head.append(element("h1", "room-title", `${bot.name} · Settings`));
  const close = button("×", "icon-button", onCancel);
  close.setAttribute("aria-label", "Close settings");
  head.append(close);

  const body = element("div", "bot-settings-body");
  card.append(head, body);
  const scroll = element("div", "view-scroll");
  scroll.append(card);
  container.replaceChildren(scroll);
  close.focus();

  const buildDelete = () => {
    const remove = button("Delete Bot", "danger-btn");
    let armed = false;
    remove.addEventListener("click", async () => {
      if (!armed) { armed = true; remove.textContent = `Confirm delete @${bot.name}`; return; }
      remove.disabled = true;
      try {
        await transport.botDelete({ bot: bot.id, confirm: true });
        await onDeleted?.(bot.id);
      } catch (error) {
        const alert = body.querySelector("[role='alert']");
        if (alert) { alert.className = "error"; alert.textContent = String(error?.message || error); alert.hidden = false; }
        armed = false;
        remove.textContent = "Delete Bot";
      } finally {
        remove.disabled = false;
      }
    });
    return remove;
  };

  const drawForm = (agents, soul) => {
    const { form } = renderBotForm({
      mode: "edit",
      bot,
      agents,
      initialSoul: soul,
      submitLabel: "Save",
      extraActions: [buildDelete()],
      onCancel,
      onSubmit: async ({ name, command, soul: nextSoul }) => {
        await transport.botUpdate({ bot: bot.id, name, command, soul: nextSoul || undefined });
        await onSaved?.(bot.id);
        return "Saved.";
      },
    });
    body.replaceChildren(form);
  };

  drawForm(cachedAgents || [], "");
  try {
    const [agentsRes, soulRes] = await Promise.all([
      cachedAgents ? Promise.resolve({ agents: cachedAgents }) : transport.agents().catch(() => ({ agents: [] })),
      transport.botRead({ bot: bot.id, path: "SOUL.md" }).catch(() => ({ content: "" })),
    ]);
    if (!body.isConnected) return;
    cachedAgents = agentsRes?.agents || [];
    drawForm(cachedAgents, soulRes?.content || "");
  } catch { /* ignore fallback */ }
}
