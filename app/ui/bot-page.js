// Bot Direct Chat workspace and decoupled Bot Settings modal (Agent, Model, Role, Delete).
import { renderBotForm } from "./bot-form.js";
import { createElement } from "react";
import { renderProjectThread } from "./project-thread.js";
import { transport } from "./src/ipc/transport.ts";
import { element } from "./ui.js";
import { BotDirectPage } from "./src/features/bots/BotDirectPage.tsx";
import { mountLegacyView } from "./src/mountLegacyView.ts";

let cachedAgents = null;
let page;

function button(text, classes, action) {
  const node = element("button", classes, text);
  node.type = "button";
  action && node.addEventListener("click", action);
  return node;
}

export function renderBotPage(bot, directProject, options) {
  const {
    records = [], tasks = [], agents = [], onTask, onTerminal, onWakeTerminal,
    onRefresh, onError, onOpenSettings, onAddBot,
  } = options;
  if (agents.length) cachedAgents = agents;
  if (!page) page = element("section", "f6-canvas project-workspace is-thread bot-direct-page");
  const syntheticProject = bot && (directProject || {
    id: bot.directProjectId, title: bot.name, bots: [bot.id],
    botSessions: [], openAsks: [], openWakes: [],
  });
  const thread = bot ? renderProjectThread(syntheticProject, records, {
    bots: [bot], tasks, onTask, onTerminal, onWakeTerminal, onRefresh, onError,
  }) : null;
  mountLegacyView(page, createElement(BotDirectPage, {
    bot, directProject, agents: cachedAgents || agents, thread,
    onTerminal, onOpenSettings, onAddBot, onRefresh, onError,
  }));
  return page;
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
