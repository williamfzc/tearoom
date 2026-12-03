// Per-Bot Status home page: Home (cross-project status-grouped tasks) and Files & Config.
import { filterTaskList, renderTaskRow } from "./room-tags.js";
import { transport } from "./transport.js";
import { avatarFill, cliBadgeNode, element, formatCommandArgv, parseCommandArgv } from "./ui.js";

export function createBotPage(container, handlers) {
  let tab = "home";
  let currentBotId = null;
  let activeFile = "SOUL.md";
  let filter = { status: "all", tag: "", query: "" };
  let notice = "";
  let error = "";
  let armedDelete = false;

  async function render(bot, snapshot) {
    if (currentBotId !== bot.id) { armedDelete = false; filter = { status: "all", tag: "", query: "" }; }
    currentBotId = bot.id;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    const av = element("span", "avatar");
    avatarFill(av, bot.name, true);
    const title = element("h1", "room-title", bot.name);
    const cliBadge = cliBadgeNode(bot.cliBadge);
    const count = element("span", "stage-pill", `${bot.activeCount} active`);
    top.append(av, title);
    if (cliBadge) top.append(cliBadge);
    top.append(count);
    if (bot.needsYouCount > 0) {
      top.append(element("span", "needs-you-badge", `${bot.needsYouCount} Needs you`));
    }
    head.append(top, element("div", "muted", bot.purpose || "No SOUL.md summary yet. Edit SOUL.md under Files & Config."));

    const tabs = element("div", "tabs");
    tabs.setAttribute("role", "tablist");
    for (const [id, label] of [["home", "Home"], ["files", "Files & Config"]]) {
      const btn = element("button", "tab-btn", label);
      btn.type = "button";
      btn.setAttribute("role", "tab");
      btn.setAttribute("aria-selected", String(tab === id));
      btn.addEventListener("click", () => { tab = id; notice = ""; error = ""; armedDelete = false; render(bot, snapshot); });
      tabs.append(btn);
    }

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    if (notice) {
      const box = element("div", "panel-box", notice);
      box.setAttribute("role", "status");
      box.setAttribute("aria-live", "polite");
      inner.append(box);
    }
    if (error) {
      const err = element("p", "error", error);
      err.setAttribute("role", "alert");
      inner.append(err);
    }

    if (tab === "home") {
      renderHomeTab(inner, bot, snapshot);
    } else {
      await renderFilesTab(inner, bot, snapshot);
    }
    scroll.append(inner);
    container.replaceChildren(head, tabs, scroll);
  }

  function renderHomeTab(inner, bot, snapshot) {
    const tasks = bot.tasks || [];
    if (tasks.length) {
      const fBar = element("div", "filter-bar");
      for (const [id, label] of [["all", "All"], ["active", "Active"], ["needs_you", "Needs you"], ["delivered", "Delivered"], ["canceled", "Canceled"]]) {
        const b = element("button", "filter-pill", label);
        b.type = "button";
        b.setAttribute("aria-pressed", String(filter.status === id));
        b.addEventListener("click", () => { filter.status = id; render(bot, snapshot); });
        fBar.append(b);
      }
      const qIn = Object.assign(document.createElement("input"), {
        className: "filter-search", placeholder: "Filter tasks…", value: filter.query,
      });
      qIn.addEventListener("input", () => { filter.query = qIn.value; renderFilteredGroups(listHost, bot, snapshot); });
      fBar.append(qIn);
      inner.append(fBar);
    }

    const listHost = element("div");
    listHost.style.display = "flex";
    listHost.style.flexDirection = "column";
    listHost.style.gap = "10px";
    inner.append(listHost);
    const any = renderFilteredGroups(listHost, bot, snapshot);
    if (any || tasks.length) return;

    const empty = element("div", "panel-box");
    if (!snapshot?.projects?.length) {
      empty.append(
        element("strong", "", `Next step: create a Project Room for @${bot.name}`),
        element("p", "muted", "Projects organize work into a coordination thread and child task Rooms across your Bots."),
      );
      const createBtn = element("button", "primary", "Create Project Room");
      createBtn.type = "button";
      createBtn.addEventListener("click", () => handlers.onCreateProject?.());
      empty.append(element("div", "inline-form"));
      empty.lastChild.append(createBtn);
    } else {
      empty.append(
        element("strong", "", `No tasks assigned to @${bot.name} yet`),
        element("p", "muted", "Create a task under any Project or mention @name in an existing Room."),
      );
      const newTaskBtn = element("button", "primary", "New task");
      newTaskBtn.type = "button";
      newTaskBtn.addEventListener("click", () => handlers.onNewTask?.(snapshot.projects[0].id));
      empty.append(element("div", "inline-form"));
      empty.lastChild.append(newTaskBtn);
    }
    inner.append(empty);
  }

  function renderFilteredGroups(host, bot, snapshot) {
    host.replaceChildren();
    const visible = filterTaskList(bot.tasks || [], filter, snapshot?.bots || []);
    const groups = [
      ["Needs you", visible.filter((t) => t.needsYou)],
      ["In progress", visible.filter((t) => !t.needsYou && t.progress === "in_progress")],
      ["Waiting", visible.filter((t) => !t.needsYou && t.progress === "waiting")],
      ["To do", visible.filter((t) => !t.needsYou && t.progress === "todo")],
      ["Delivered", visible.filter((t) => t.progress === "delivered")],
      ["Canceled", visible.filter((t) => t.progress === "canceled")],
    ];
    let any = false;
    for (const [label, list] of groups) {
      if (!list.length) continue;
      any = true;
      host.append(element("h3", "section-heading", `${label} (${list.length})`));
      const cardList = element("div", "hairline-list");
      for (const t of list) cardList.append(renderTaskRow(t, snapshot?.bots || [], handlers.onOpenRoom, { showParent: true }));
      host.append(cardList);
    }
    if (!any && (bot.tasks || []).length) {
      host.append(element("p", "helper-text", "No tasks match this filter."));
    }
    return any;
  }

  async function renderFilesTab(inner, bot, snapshot) {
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
        notice = "Saved Bot config. Running panels keep their current process until restarted.";
        await handlers.onRefresh();
      } catch (e) { error = String(e?.message || e); render(bot, snapshot); }
    });
    const delBtn = element("button", "danger-btn", armedDelete ? `Confirm delete @${bot.name}` : "Delete Bot");
    delBtn.type = "button";
    delBtn.addEventListener("click", async () => {
      if (!armedDelete) { armedDelete = true; delBtn.textContent = `Confirm delete @${bot.name}`; return; }
      error = "";
      try { await transport.botDelete({ bot: bot.id }); await handlers.onRefresh(); }
      catch (e) { armedDelete = false; error = String(e?.message || e); render(bot, snapshot); }
    });
    const row = element("div", "inline-form");
    row.append(saveCfg, delBtn);
    cfgBox.append(
      meta,
      element("span", "field-label", "Display name"), nameIn,
      element("span", "field-label", "Launch command"), cmdIn,
      element("p", "helper-text", "Applies to newly started panels; changes never rewrite past records."),
      row,
    );
    inner.append(cfgBox);

    const filesRes = await transport.botFilesList({ bot: bot.id });
    const files = filesRes?.files || [];
    if (!files.some((f) => f.path === activeFile) && files.length) activeFile = files[0].path;
    const fileData = files.length ? await transport.botFileRead({ bot: bot.id, path: activeFile }) : { content: "", readonly: true };

    const grid = element("div", "files-grid panel-box");
    const list = element("div", "file-list");
    for (const f of files) {
      const item = element("button", "file-item", f.readonly ? `${f.path} (read-only)` : f.path);
      item.type = "button";
      item.setAttribute("aria-current", String(f.path === activeFile));
      item.addEventListener("click", () => { activeFile = f.path; render(bot, snapshot); });
      list.append(item);
    }
    const editor = element("div");
    const area = Object.assign(document.createElement("textarea"), {
      className: "text-area mono-input", rows: 12, value: fileData.content || "", readOnly: Boolean(fileData.readonly),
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
      } catch (e) { error = String(e?.message || e); render(bot, snapshot); }
    });
    editor.append(element("strong", "mono", activeFile), area, element("div", "inline-form"));
    editor.lastChild.append(saveFile);
    grid.append(list, editor);
    inner.append(grid);
  }

  return { render, currentId: () => currentBotId };
}
