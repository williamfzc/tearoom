// Per-Bot Status home page: Home (cross-project status-grouped tasks) and Files & Config.
import { parseCommandArgv } from "./onboarding.js";
import { transport } from "./transport.js";
import { avatarFill, element, stageLabel } from "./ui.js";

export function createBotPage(container, handlers) {
  let tab = "home";
  let currentBotId = null;
  let activeFile = "SOUL.md";
  let notice = "";
  let error = "";

  async function render(bot) {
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
    head.append(top, element("div", "muted", bot.purpose || "No SOUL.md summary yet."));

    const tabs = element("div", "tabs");
    for (const [id, label] of [["home", "Home"], ["files", "Files & Config"]]) {
      const btn = element("button", "tab-btn", label);
      btn.type = "button";
      btn.setAttribute("aria-selected", String(tab === id));
      btn.addEventListener("click", () => { tab = id; notice = ""; error = ""; render(bot); });
      tabs.append(btn);
    }

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    if (notice) inner.append(element("div", "panel-box", notice));
    if (error) inner.append(element("p", "error", error));

    if (tab === "home") {
      renderHomeTab(inner, bot, handlers);
    } else {
      await renderFilesTab(inner, bot);
    }
    scroll.append(inner);
    container.replaceChildren(head, tabs, scroll);
  }

  function renderHomeTab(inner, bot, handlers) {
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
      inner.append(element("h3", "", `${label} (${list.length})`));
      for (const t of list) {
        const row = element("button", "task-row-card");
        row.type = "button";
        const left = element("div");
        left.append(
          element("strong", "", t.title),
          element("div", "muted", `${t.parentTitle || "Project"} · ${stageLabel(t.progress, t.waitingOn)}`),
        );
        row.append(left);
        if (t.needsYou) row.append(element("span", "needs-you-badge", "Needs you"));
        row.addEventListener("click", () => handlers.onOpenRoom(t.id));
        inner.append(row);
      }
    }
    if (!any) inner.append(element("p", "muted", "No assigned task Rooms yet."));
  }

  async function renderFilesTab(inner, bot) {
    const cfgBox = element("div", "panel-box");
    cfgBox.append(element("div", "muted", `Immutable id: ${bot.id} · Home: ${bot.home}`));
    const nameIn = Object.assign(document.createElement("input"), { className: "text-input", value: bot.name });
    const cmdIn = Object.assign(document.createElement("textarea"), { className: "text-area", value: JSON.stringify(bot.command) });
    const saveCfg = element("button", "primary", "Save config");
    saveCfg.type = "button";
    saveCfg.addEventListener("click", async () => {
      error = ""; notice = "";
      try {
        await transport.botUpdate({ bot: bot.id, name: nameIn.value.trim(), command: parseCommandArgv(cmdIn.value), soul: null });
        notice = "Saved Bot config (running panels keep their current process).";
        await handlers.onRefresh();
      } catch (e) { error = String(e?.message || e); render(bot); }
    });
    const delBtn = element("button", "danger-btn", "Delete Bot");
    delBtn.type = "button";
    delBtn.addEventListener("click", async () => {
      error = "";
      try { await transport.botDelete({ bot: bot.id }); await handlers.onRefresh(); }
      catch (e) { error = String(e?.message || e); render(bot); }
    });
    const row = element("div", "inline-form");
    row.append(saveCfg, delBtn);
    cfgBox.append(element("span", "field-label", "Display name"), nameIn, element("span", "field-label", "Command argv"), cmdIn, row);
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
      item.addEventListener("click", () => { activeFile = f.path; render(bot); });
      list.append(item);
    }
    const editor = element("div");
    const area = Object.assign(document.createElement("textarea"), {
      className: "text-area", rows: 12, value: fileData.content || "", readOnly: Boolean(fileData.readonly),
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
      } catch (e) { error = String(e?.message || e); render(bot); }
    });
    editor.append(element("strong", "", activeFile), area, element("div", "inline-form"));
    editor.lastChild.append(saveFile);
    grid.append(list, editor);
    inner.append(grid);
  }

  return { render, currentId: () => currentBotId };
}
