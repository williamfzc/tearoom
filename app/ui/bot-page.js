// Minimal Bot settings page: Bot switcher, + New Bot, Name, Launch command, Delete, and member Projects.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

function control(text, classes = "secondary") {
  return Object.assign(element("button", classes, text), { type: "button" });
}

function field(label, input) {
  const wrap = element("label", "bot-field");
  wrap.append(element("span", "field-label", label), input);
  return wrap;
}

function showNotice(node, text, error = false) {
  node.textContent = text;
  node.className = error ? "error" : "muted";
  node.hidden = !text;
}

function config(bot, onRefresh) {
  const box = element("section", "bot-section bot-form");
  const name = Object.assign(element("input", "text-input"), { name: "name", value: bot.name });
  const command = Object.assign(element("textarea", "text-area mono-input"), {
    name: "command", value: formatCommandArgv(bot.command), rows: 3, spellcheck: false,
  });
  const status = element("p");
  status.setAttribute("role", "status");
  status.hidden = true;
  const save = control("Save", "primary");
  const remove = control("Delete Bot", "danger-btn");
  let armed = false;
  save.addEventListener("click", async () => {
    save.disabled = true;
    armed = false;
    remove.textContent = "Delete Bot";
    try {
      await transport.botUpdate({ bot: bot.id, name: name.value.trim(), command: parseCommandArgv(command.value) });
      showNotice(status, "Saved.");
      await onRefresh();
    } catch (error) {
      showNotice(status, String(error?.message || error), true);
    } finally {
      save.disabled = false;
    }
  });
  remove.addEventListener("click", async () => {
    if (!armed) { armed = true; remove.textContent = `Confirm delete @${bot.name}`; return; }
    remove.disabled = true;
    try {
      await transport.botDelete({ bot: bot.id, confirm: true });
      await onRefresh();
    } catch (error) {
      showNotice(status, String(error?.message || error), true);
      armed = false;
      remove.textContent = "Delete Bot";
    } finally {
      remove.disabled = false;
    }
  });
  const actions = element("div", "inline-form");
  actions.append(save, remove);
  box.append(field("Display name", name), field("Launch command", command), actions, status);
  return box;
}

export function renderBotPage(bot, projects, { bots = [], onRefresh, onProject, onSelectBot, onAddBot }) {
  const page = element("section", "f6-canvas bot-page");
  if (!bot) {
    const head = element("header", "f6-head");
    const left = element("div", "f6-head-left");
    left.append(element("h1", "room-title", "Bots"));
    const right = element("div", "head-actions");
    const add = control("+ New Bot", "primary");
    add.addEventListener("click", () => onAddBot?.());
    right.append(add);
    head.append(left, right);
    const empty = element("div", "empty-panel");
    empty.append(element("p", "muted", "No bots yet. Create a Bot to connect an Agent CLI."));
    page.append(head, empty);
    return page;
  }
  const memberProjects = projects.filter((project) => project.bots.some((member) => (member.id || member) === bot.id));

  const head = element("header", "f6-head");
  const left = element("div", "f6-head-left");
  left.append(element("h1", "room-title", bot.name));
  const right = element("div", "head-actions");
  if (bots.length > 1) {
    const switcher = element("div", "bot-switcher");
    for (const row of bots) {
      const pill = control(row.name, "toggle-pill");
      pill.setAttribute("aria-pressed", String(row.id === bot.id));
      pill.addEventListener("click", () => onSelectBot?.(row.id));
      switcher.append(pill);
    }
    right.append(switcher);
  }
  const add = control("+ New Bot", "secondary");
  add.addEventListener("click", () => onAddBot?.());
  right.append(add);
  head.append(left, right);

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

  page.append(head, config(bot, onRefresh), membership);
  return page;
}
