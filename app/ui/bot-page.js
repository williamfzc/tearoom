// Per-Bot Status home page: quiet grouped cross-project queue + on-demand Memory & Config Side Peek.
import { filterTaskList, renderGroupedTasks } from "./room-tags.js";
import { transport } from "./transport.js";
import { avatarFill, element, formatCommandArgv, parseCommandArgv } from "./ui.js";

export function createBotPage(container, handlers) {
  let currentBotId = null;
  let selectedTaskId = null;
  let activeFile = "SOUL.md";
  let filter = { status: "active", tag: "", query: "" };
  let expandedGroups = new Set();
  let notice = "";
  let error = "";
  let armedDelete = false;

  async function render(bot, snapshot) {
    if (currentBotId !== bot.id) {
      armedDelete = false;
      filter = { status: "active", tag: "", query: "" };
      expandedGroups = new Set();
      notice = "";
      error = "";
    }
    currentBotId = bot.id;

    const head = element("header", "room-head");
    head.setAttribute("data-tauri-drag-region", "");
    const top = element("div", "room-head-top");
    const av = element("span", "avatar");
    avatarFill(av, bot.name, true);
    const title = element("h1", "room-title", bot.name);
    top.append(av, title);

    const actions = element("div", "head-actions");
    if (bot.needsYouCount > 0) {
      const n = element("span", "mono", `${bot.needsYouCount} needs you`);
      n.style.color = "var(--warn)";
      actions.append(n);
    }
    if (bot.activeCount > 0) {
      const a = element("span", "mono", `${bot.activeCount} working`);
      a.style.color = "var(--accent)";
      actions.append(a);
    }
    const cfgBtn = element("button", "secondary", "Memory & Config");
    cfgBtn.type = "button";
    cfgBtn.addEventListener("click", () => {
      notice = ""; error = ""; armedDelete = false;
      handlers.onPeekBotConfig?.(bot, (host) => renderConfigSheet(host, bot, snapshot));
    });
    actions.append(cfgBtn);
    top.append(actions);
    head.append(top);
    if (bot.purpose) head.append(element("div", "muted", bot.purpose));

    const tabs = element("div", "tabs");
    tabs.setAttribute("role", "tablist");
    for (const [id, label] of [["active", "Active"], ["needs_you", "Needs you"], ["delivered", "Delivered"], ["all", "All"]]) {
      const btn = element("button", "tab-btn", label);
      btn.type = "button";
      btn.setAttribute("role", "tab");
      btn.setAttribute("aria-selected", String(filter.status === id));
      btn.addEventListener("click", () => { filter.status = id; render(bot, snapshot); });
      tabs.append(btn);
    }

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    const tasks = bot.tasks || [];
    const listHost = element("div", "task-groups-host");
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
    container.replaceChildren(head, tabs, scroll, buildDirectChatBar(bot));
  }

  function buildDirectChatBar(bot) {
    const form = element("form", "composer");
    form.autocomplete = "off";
    const inner = element("div", "composer-inner");
    const shell = element("div", "input-shell");
    const draft = element("div", "draft");
    const input = Object.assign(document.createElement("textarea"), {
      rows: 1,
      name: "direct_message",
      placeholder: `Message @${bot.name}…`,
    });
    input.id = "bot-direct-input";
    input.style.cssText = "display:block;width:100%;resize:none;border:0;background:transparent;padding:4px 2px;max-height:140px;line-height:1.5;outline:none;";
    input.setAttribute("aria-label", `Message @${bot.name}`);
    draft.append(input);
    const sendBtn = Object.assign(element("button", "send addressed", "Send"), { type: "submit" });
    sendBtn.setAttribute("aria-label", `Send to @${bot.name}`);
    shell.append(draft, sendBtn);
    const errEl = element("p", "error");
    errEl.hidden = true;
    inner.append(shell, errEl);
    form.append(inner);
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); form.requestSubmit(); }
    });
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const text = input.value.trim();
      if (!text) return;
      errEl.hidden = true;
      sendBtn.disabled = true;
      try {
        await handlers.onDirectMessage?.(bot, text);
        input.value = "";
      } catch (err) {
        errEl.textContent = String(err?.message || err);
        errEl.hidden = false;
      } finally {
        sendBtn.disabled = false;
      }
    });
    return form;
  }

  function renderEmpty(inner, bot, snapshot) {
    const empty = element("div", "panel-box");
    if (!snapshot?.projects?.length) {
      empty.append(
        element("strong", "", `Create a Project Room for @${bot.name}`),
        element("p", "muted", "Projects organize work into child task Rooms across your Bots."),
      );
      const createBtn = element("button", "primary", "Create Project Room");
      createBtn.type = "button";
      createBtn.addEventListener("click", () => handlers.onCreateProject?.());
      const row = element("div", "inline-form");
      row.append(createBtn);
      empty.append(row);
    } else {
      empty.append(element("strong", "", `No tasks assigned to @${bot.name} yet`));
      const newTaskBtn = element("button", "primary", "New task");
      newTaskBtn.type = "button";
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

  async function renderConfigSheet(host, bot, snapshot) {
    const rebuild = () => renderConfigSheet(host, bot, snapshot);
    host.replaceChildren();
    if (notice) {
      const box = element("div", "panel-box", notice);
      box.setAttribute("role", "status");
      host.append(box);
    }
    if (error) {
      const err = element("p", "error", error);
      err.setAttribute("role", "alert");
      host.append(err);
    }

    const cfgBox = element("div", "panel-box");
    const meta = element("div", "kv-meta");
    meta.append(element("span", "mono", `id: ${bot.id}`), element("span", "mono", `home: ${bot.home}`));
    const nameIn = Object.assign(document.createElement("input"), { className: "text-input", value: bot.name, autocomplete: "off", spellcheck: false });
    const cmdIn = Object.assign(document.createElement("textarea"), { className: "text-area mono-input", value: formatCommandArgv(bot.command), autocomplete: "off", spellcheck: false });
    const saveCfg = element("button", "primary", "Save config");
    saveCfg.type = "button";
    saveCfg.addEventListener("click", async () => {
      error = ""; notice = ""; armedDelete = false;
      try {
        await transport.botUpdate({ bot: bot.id, name: nameIn.value.trim(), command: parseCommandArgv(cmdIn.value), soul: null });
        notice = "Saved Bot config.";
        await handlers.onRefresh();
        await rebuild();
      } catch (e) { error = String(e?.message || e); await rebuild(); }
    });
    const delBtn = element("button", "danger-btn", armedDelete ? `Confirm delete @${bot.name}` : "Delete Bot");
    delBtn.type = "button";
    delBtn.addEventListener("click", async () => {
      if (!armedDelete) { armedDelete = true; delBtn.textContent = `Confirm delete @${bot.name}`; return; }
      error = "";
      try { await transport.botDelete({ bot: bot.id }); await handlers.onRefresh(); }
      catch (e) { armedDelete = false; error = String(e?.message || e); await rebuild(); }
    });
    const row = element("div", "inline-form");
    row.append(saveCfg, delBtn);
    cfgBox.append(meta, element("span", "field-label", "Display name"), nameIn, element("span", "field-label", "Launch command"), cmdIn, row);
    host.append(cfgBox);

    const filesRes = await transport.botFilesList({ bot: bot.id });
    const files = filesRes?.files || [];
    if (!files.some((f) => f.path === activeFile) && files.length) activeFile = files[0].path;
    const fileData = files.length ? await transport.botFileRead({ bot: bot.id, path: activeFile }) : { content: "", readonly: true };

    const fileBox = element("div", "panel-box");
    const fileList = element("div", "chip-row");
    fileList.style.marginBottom = "10px";
    for (const f of files) {
      const item = element("button", "toggle-pill mono", f.readonly ? `${f.path} (read-only)` : f.path);
      item.type = "button";
      item.setAttribute("aria-pressed", String(f.path === activeFile));
      item.addEventListener("click", () => { activeFile = f.path; rebuild(); });
      fileList.append(item);
    }
    const area = Object.assign(document.createElement("textarea"), {
      className: "text-area mono-input", rows: 10, value: fileData.content || "", readOnly: Boolean(fileData.readonly),
    });
    const saveFile = element("button", "secondary", "Save file");
    saveFile.type = "button";
    saveFile.disabled = Boolean(fileData.readonly);
    saveFile.addEventListener("click", async () => {
      error = ""; notice = "";
      try {
        await transport.botFileWrite({ bot: bot.id, path: activeFile, content: area.value });
        notice = `Saved ${activeFile}`;
        await handlers.onRefresh();
        await rebuild();
      } catch (e) { error = String(e?.message || e); await rebuild(); }
    });
    const fRow = element("div", "inline-form");
    fRow.append(saveFile);
    fileBox.append(fileList, area, fRow);
    host.append(fileBox);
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

  return { render, setSelectedTask, currentId: () => currentBotId };
}
