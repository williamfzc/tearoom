// Bot settings page: Bot switcher with model summary, Agent/Model/Role editor, Delete, and member Projects.
import { renderBotForm, summarizeBot } from "./bot-form.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

let cachedAgents = null;

function control(text, classes = "secondary") {
  return Object.assign(element("button", classes, text), { type: "button" });
}

function switcherBar(bots, activeId, agents, onSelectBot) {
  const bar = element("div", "bot-tabs");
  for (const row of bots) {
    const btn = control("", "bot-tab");
    btn.dataset.botId = row.id;
    btn.setAttribute("aria-pressed", String(row.id === activeId));
    btn.append(
      element("span", "bot-tab-name", row.name),
      element("span", "bot-tab-model", summarizeBot(row, agents)),
    );
    btn.addEventListener("click", () => onSelectBot?.(row.id));
    bar.append(btn);
  }
  return bar;
}

export function renderBotPage(bot, projects, { bots = [], onRefresh, onProject, onSelectBot, onAddBot }) {
  const page = element("section", "f6-canvas bot-page");
  const head = element("header", "f6-head");
  const left = element("div", "f6-head-left");
  left.append(element("h1", "room-title", "Bots"));
  const right = element("div", "head-actions");
  const add = control("+ New Bot", bot ? "secondary" : "primary");
  add.addEventListener("click", () => onAddBot?.());
  right.append(add);
  head.append(left, right);
  page.append(head);

  if (!bot) {
    const empty = element("div", "empty-panel");
    empty.append(element("p", "muted", "No bots yet. Create a Bot to connect an Agent CLI."));
    page.append(empty);
    return page;
  }

  const tabsHost = element("div", "bot-tabs-host");
  const formHost = element("div", "bot-section bot-form-host");
  const drawTabs = (agents) => {
    if (bots.length) tabsHost.replaceChildren(switcherBar(bots, bot.id, agents, onSelectBot));
  };
  drawTabs(cachedAgents || []);

  const buildDelete = () => {
    const remove = control("Delete Bot", "danger-btn");
    let armed = false;
    remove.addEventListener("click", async () => {
      if (!armed) { armed = true; remove.textContent = `Confirm delete @${bot.name}`; return; }
      remove.disabled = true;
      try {
        await transport.botDelete({ bot: bot.id, confirm: true });
        await onRefresh();
      } catch (error) {
        const alert = formHost.querySelector("[role='alert']");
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
      onSubmit: async ({ name, command, soul: nextSoul }) => {
        await transport.botUpdate({ bot: bot.id, name, command, soul: nextSoul || undefined });
        await onRefresh();
        return "Saved.";
      },
    });
    formHost.replaceChildren(form);
  };

  drawForm(cachedAgents || [], "");
  Promise.all([
    cachedAgents ? Promise.resolve({ agents: cachedAgents }) : transport.agents().catch(() => ({ agents: [] })),
    transport.botRead({ bot: bot.id, path: "SOUL.md" }).catch(() => ({ content: "" })),
  ]).then(([agentsRes, soulRes]) => {
    if (!formHost.isConnected || formHost.contains(document.activeElement)) return;
    cachedAgents = agentsRes?.agents || [];
    drawTabs(cachedAgents);
    drawForm(cachedAgents, soulRes?.content || "");
  });

  const memberProjects = projects.filter((project) => project.bots.some((member) => (member.id || member) === bot.id));
  const membership = element("section", "bot-section");
  membership.append(element("h2", "section-title", "Projects"));
  if (memberProjects.length) {
    const list = element("div", "bot-projects-list");
    for (const project of memberProjects) {
      const link = control(project.title, "task-row");
      link.addEventListener("click", () => onProject(project.id));
      list.append(link);
    }
    membership.append(list);
  } else {
    membership.append(element("p", "muted", "No member Projects."));
  }

  page.append(tabsHost, formHost, membership);
  return page;
}
