// Bot Config tab: name, launch command, delete, and the Bot-home Markdown files.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

export function createBotConfig() {
  let activeFile = "SOUL.md";
  let notice = "";
  let error = "";
  let armedDelete = false;
  let currentBotId = null;

  async function render(host, bot, handlers) {
    if (currentBotId !== bot.id) {
      currentBotId = bot.id;
      activeFile = "SOUL.md";
      notice = "";
      error = "";
      armedDelete = false;
    }
    const rebuild = () => render(host, bot, handlers);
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
    const saveCfg = Object.assign(element("button", "primary", "Save config"), { type: "button" });
    saveCfg.addEventListener("click", async () => {
      error = ""; notice = ""; armedDelete = false;
      try {
        await transport.botUpdate({ bot: bot.id, name: nameIn.value.trim(), command: parseCommandArgv(cmdIn.value), soul: null });
        notice = "Saved Bot config.";
        await handlers.onRefresh();
        await rebuild();
      } catch (e) { error = String(e?.message || e); await rebuild(); }
    });
    const delBtn = Object.assign(element("button", "danger-btn", armedDelete ? `Confirm delete @${bot.name}` : "Delete Bot"), { type: "button" });
    delBtn.addEventListener("click", async () => {
      // The second click is the confirmation the CLI asks for once a direct Room exists.
      if (!armedDelete) { armedDelete = true; delBtn.textContent = `Confirm delete @${bot.name}`; return; }
      error = "";
      try { await transport.botDelete({ bot: bot.id, confirm: true }); await handlers.onRefresh(); }
      catch (e) { armedDelete = false; error = String(e?.message || e); await rebuild(); }
    });
    const row = element("div", "inline-form");
    row.append(saveCfg, delBtn);
    cfgBox.append(
      meta,
      element("span", "field-label", "Display name"), nameIn,
      element("span", "field-label", "Launch command"), cmdIn,
      element("p", "helper-text", "Launch changes apply only to newly started panels."),
      row,
      element("p", "helper-text", "Deleting a Bot also deletes its direct conversation with you."),
    );
    host.append(cfgBox);

    const filesRes = await transport.botFilesList({ bot: bot.id });
    if (currentBotId !== bot.id) return;
    const files = filesRes?.files || [];
    if (!files.some((f) => f.path === activeFile) && files.length) activeFile = files[0].path;
    const fileData = files.length ? await transport.botFileRead({ bot: bot.id, path: activeFile }) : { content: "", readonly: true };

    const fileBox = element("div", "panel-box");
    const fileList = element("div", "chip-row");
    fileList.style.marginBottom = "10px";
    for (const f of files) {
      const item = Object.assign(element("button", "toggle-pill mono", f.readonly ? `${f.path} (read-only)` : f.path), { type: "button" });
      item.setAttribute("aria-pressed", String(f.path === activeFile));
      item.addEventListener("click", () => { activeFile = f.path; rebuild(); });
      fileList.append(item);
    }
    const area = Object.assign(document.createElement("textarea"), {
      className: "text-area mono-input", rows: 10, value: fileData.content || "", readOnly: Boolean(fileData.readonly),
    });
    const saveFile = Object.assign(element("button", "secondary", "Save file"), { type: "button" });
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

  return { render };
}
