// Per-Bot Status home page: Home (cross-project status-grouped tasks) and Files & Config.
import { transport } from "./transport.js";
import { avatarFill, element, formatCommandArgv, parseCommandArgv, stageDotClass, stageLabel } from "./ui.js";

export function createBotPage(container, handlers) {
  let tab = "home";
  let currentBotId = null;
  let activeFile = "SOUL.md";
  let notice = "";
  let error = "";
  let armedDelete = false;

  async function render(bot, snapshot) {
    if (currentBotId !== bot.id) armedDelete = false;
    currentBotId = bot.id;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    const av = element("span", "avatar");
    avatarFill(av, bot.name, true);
    const title = element("h1", "room-title", bot.name);
    const count = element("span", "stage-pill", `${bot.activeCount} active`);
    top.append(av, title, count);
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
    const groups = [
      ["Needs you", bot.tasks.filter((t) => t.needsYou)],
      ["In progress", bot.tasks.filter((t) => !t.needsYou && t.progress === "in_progress")],
      ["Waiting", bot.tasks.filter((t) => !t.needsYou && t.progress === "waiting")],
      ["To do", bot.tasks.filter((t) => !t.needsYou && t.progress === "todo")],
      ["Delivered", bot.tasks.filter((t) => t.progress === "delivered")],
    ];
    let any = false;
    for (const [label, list] of groups) {
      if (!list.length) continue;
      any = true;
      inner.append(element("h3", "section-heading", `${label} (${list.length})`));
      const cardList = element("div", "hairline-list");
      for (const t of list) {
        const row = element("button", "hairline-row");
        row.type = "button";
        const main = element("div", "hairline-row-main");
        main.append(
          element("span", "hairline-row-title", t.title),
          element("span", "hairline-row-meta", `${t.parentTitle || "Project"} · ${stageLabel(t.progress, t.waitingOn)}`),
        );
        row.append(element("span", stageDotClass(t.progress, t.needsYou)), main);
        if (t.needsYou) row.append(element("span", "needs-you-badge", "Needs you"));
        row.addEventListener("click", () => handlers.onOpenRoom(t.id));
        cardList.append(row);
      }
      inner.append(cardList);
    }
    if (any) return;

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
