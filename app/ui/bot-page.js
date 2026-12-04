// Per-Bot page: Chat with the Bot, its cross-project tasks, and its Config, one tab at a time.
import { createBotChat } from "./bot-chat.js";
import { createBotConfig } from "./bot-config.js";
import { filterTaskList, renderGroupedTasks } from "./room-tags.js";
import { avatarFill, element, needsYouReasons, taskStateKey } from "./ui.js";

const TABS = [["chat", "Chat"], ["tasks", "Tasks"], ["config", "Config"]];

export function createBotPage(container, handlers) {
  const chat = createBotChat();
  const config = createBotConfig();
  let currentBotId = null;
  let activeTab = "chat"; // "chat" | "tasks" | "config"
  let selectedTaskId = null;
  let filter = { status: "active", tag: "", query: "" };
  let expandedGroups = new Set();
  let tasksKey = "";
  let renderVersion = 0;

  async function render(bot, snapshot) {
    const version = ++renderVersion;
    tasksKey = taskStateKey(bot.tasks);
    if (currentBotId !== bot.id) {
      currentBotId = bot.id;
      activeTab = "chat";
      filter = { status: "active", tag: "", query: "" };
      expandedGroups = new Set();
    }

    const head = element("header", "room-head");
    head.setAttribute("data-tauri-drag-region", "");
    const top = element("div", "room-head-top");
    const av = element("span", "avatar");
    avatarFill(av, bot.name, true);
    const tabs = element("div", "head-tabs");
    tabs.setAttribute("role", "tablist");
    // The badge counts tasks with something left to do: still open, or closed but needing the owner.
    const attention = (bot.tasks || []).filter((t) => (t.progress !== "delivered" && t.progress !== "canceled") || needsYouReasons(t).length).length;
    for (const [id, label] of TABS) {
      const btn = element("button", "tab-btn", id === "tasks" && attention ? `Tasks (${attention})` : label);
      btn.type = "button";
      btn.dataset.tab = id;
      btn.setAttribute("role", "tab");
      btn.setAttribute("aria-selected", String(activeTab === id));
      btn.addEventListener("click", () => { activeTab = id; render(bot, snapshot); });
      tabs.append(btn);
    }
    const actions = element("div", "head-actions");
    if (bot.needsYouCount > 0) {
      const n = element("span", "mono", `${bot.needsYouCount} needs you`);
      n.style.color = "var(--warn)";
      actions.append(n);
    }
    if (bot.activeCount > 0) {
      const a = element("span", "mono", `${bot.activeCount} active`);
      a.style.color = "var(--accent)";
      actions.append(a);
    }
    top.append(av, element("h1", "room-title", bot.name), tabs, actions);
    head.append(top);
    if (bot.purpose) head.append(element("div", "muted", bot.purpose));

    const body = element("div", "tab-body");
    if (activeTab === "chat") {
      body.append(chat.host);
      await chat.render(bot, snapshot, handlers);
    } else if (activeTab === "tasks") {
      renderTasks(body, bot, snapshot);
    } else {
      await config.render(body, bot, handlers);
    }
    if (renderVersion === version) container.replaceChildren(head, body);
  }

  function renderTasks(body, bot, snapshot) {
    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    const tasks = bot.tasks || [];
    const listHost = element("div", "task-groups-host");
    const statusRow = element("div", "filter-bar");
    for (const [id, label] of [["active", "Active"], ["needs_you", "Needs you"], ["delivered", "Delivered"], ["all", "All"]]) {
      const btn = Object.assign(element("button", "filter-pill", label), { type: "button" });
      btn.dataset.status = id;
      btn.setAttribute("aria-pressed", String(filter.status === id));
      btn.addEventListener("click", () => { filter.status = id; render(bot, snapshot); });
      statusRow.append(btn);
    }
    inner.append(statusRow);
    if (tasks.length) {
      const qIn = Object.assign(document.createElement("input"), {
        className: "filter-search", placeholder: "Filter tasks…", value: filter.query,
      });
      qIn.addEventListener("input", () => { filter.query = qIn.value; renderFilteredGroups(listHost, bot, snapshot); });
      const bar = element("div", "filter-bar");
      bar.append(qIn);
      inner.append(bar);
    }
    inner.append(listHost);
    const any = renderFilteredGroups(listHost, bot, snapshot);
    if (!any && !tasks.length) renderEmpty(inner, bot, snapshot);
    scroll.append(inner);
    body.append(scroll);
  }

  function renderEmpty(inner, bot, snapshot) {
    const empty = element("div", "panel-box");
    if (!snapshot?.projects?.length) {
      empty.append(
        element("strong", "", `Create a Project Room for @${bot.name}`),
        element("p", "muted", "Projects organize work into child task Rooms across your Bots."),
      );
      const createBtn = Object.assign(element("button", "primary", "Create Project Room"), { type: "button" });
      createBtn.addEventListener("click", () => handlers.onCreateProject?.());
      const row = element("div", "inline-form");
      row.append(createBtn);
      empty.append(row);
    } else {
      empty.append(element("strong", "", `No tasks assigned to @${bot.name} yet`));
      const newTaskBtn = Object.assign(element("button", "primary", "New task"), { type: "button" });
      newTaskBtn.addEventListener("click", () => handlers.onNewTask?.(snapshot.projects[0].id));
      const row = element("div", "inline-form");
      row.append(newTaskBtn);
      empty.append(row);
    }
    inner.append(empty);
  }

  function renderFilteredGroups(host, bot, snapshot) {
    const visible = filterTaskList(bot.tasks || [], filter, snapshot?.bots || []);
    const count = renderGroupedTasks(host, visible, snapshot?.bots || [], handlers.onPeekRoom || handlers.onOpenRoom, {
      showParent: true,
      selectedId: selectedTaskId,
      foldHistoryLimit: filter.query ? 0 : 5,
      expandedGroups,
      onToggleExpand: () => renderFilteredGroups(host, bot, snapshot),
    });
    if (!count && (bot.tasks || []).length) {
      host.append(element("p", "helper-text", "No tasks match this filter."));
    }
    return count > 0;
  }

  function setSelectedTask(id) {
    selectedTaskId = id;
    for (const row of container.querySelectorAll(".hairline-row[data-task-id]")) {
      const on = Boolean(id && row.dataset.taskId === id);
      row.classList.toggle("selected", on);
      if (on) row.setAttribute("aria-current", "true");
      else row.removeAttribute("aria-current");
    }
  }

  return {
    render,
    setSelectedTask,
    poll: (bot, snapshot) => chat.poll(bot, snapshot),
    currentId: () => currentBotId,
    activeTab: () => activeTab,
    tasksChanged: (bot) => taskStateKey(bot.tasks) !== tasksKey,
    // Only the Config tab holds form state worth protecting from a re-render.
    isEditing: () => Boolean(container.querySelector("input:focus, textarea:focus")),
  };
}
