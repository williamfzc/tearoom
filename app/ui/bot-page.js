// Bot configuration, scoped Markdown editing, and navigation to member Projects.
import { transport } from "./transport.js";
import { element, formatCommandArgv, parseCommandArgv } from "./ui.js";

const selectedFile = new Map();
const drafts = new Map();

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
  const box = element("section", "panel-box bot-form");
  const name = Object.assign(element("input", "text-input"), { name: "name", value: bot.name });
  const command = Object.assign(element("textarea", "text-area mono-input"), {
    name: "command", value: formatCommandArgv(bot.command), rows: 3, spellcheck: false,
  });
  const status = element("p");
  status.setAttribute("role", "status");
  status.hidden = true;
  const save = control("Save config", "primary");
  const remove = control("Delete Bot", "danger-btn");
  let armed = false;
  save.addEventListener("click", async () => {
    save.disabled = true;
    armed = false;
    remove.textContent = "Delete Bot";
    try {
      await transport.botUpdate({ bot: bot.id, name: name.value.trim(), command: parseCommandArgv(command.value) });
      showNotice(status, "Saved Bot config.");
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
  const metadata = element("div", "kv-meta");
  metadata.append(element("span", "mono", bot.id), element("span", "mono", bot.home));
  const actions = element("div", "inline-form");
  actions.append(save, remove);
  box.append(metadata, field("Display name", name), field("Launch command", command), actions, status);
  return box;
}

function files(bot) {
  const section = element("section", "panel-box bot-files");
  const tabs = element("div", "chip-row");
  const details = element("div");
  const noteForm = element("form", "inline-form");
  noteForm.hidden = true;
  const noteName = Object.assign(element("input", "text-input"), {
    name: "note_name", placeholder: "Topic name", required: true,
  });
  noteName.setAttribute("aria-label", "Memory note name");
  const create = control("Add note");
  create.type = "submit";
  noteForm.append(noteName, create);
  const newNote = control("New memory note");
  newNote.addEventListener("click", () => { noteForm.hidden = !noteForm.hidden; if (!noteForm.hidden) noteName.focus(); });
  section.append(element("h2", "section-title", "Bot files"), tabs, details, newNote, noteForm);
  let entries = [];
  let request = 0;

  async function loadEntries() {
    entries = (await transport.botFiles({ bot: bot.id })).files || [];
    if (!entries.length) return;
    const active = entries.some(({ path }) => path === selectedFile.get(bot.id))
      ? selectedFile.get(bot.id) : entries[0].path;
    await show(active);
  }

  function renderTabs(active) {
    tabs.replaceChildren(...entries.map(({ path, readonly }) => {
      const tab = control(path, "toggle-pill mono");
      tab.setAttribute("aria-pressed", String(path === active));
      if (readonly) tab.title = "Read only";
      tab.addEventListener("click", () => show(path));
      return tab;
    }));
  }

  async function show(path, empty = false) {
    const generation = ++request;
    selectedFile.set(bot.id, path);
    renderTabs(path);
    const status = element("p", "muted", empty ? "" : "Loading file…");
    status.setAttribute("role", "status");
    details.replaceChildren(status);
    try {
      const data = empty ? { content: "", readonly: false } : await transport.botRead({ bot: bot.id, path });
      if (generation !== request) return;
      const key = `${bot.id}:${path}`;
      const editor = Object.assign(element("textarea", "text-area mono-input"), {
        name: "bot_file_content", rows: 10, value: drafts.get(key) ?? data.content ?? "",
        readOnly: Boolean(data.readonly), spellcheck: false,
      });
      editor.setAttribute("aria-label", path);
      editor.addEventListener("input", () => drafts.set(key, editor.value));
      const save = control("Save file");
      save.disabled = editor.readOnly;
      save.addEventListener("click", async () => {
        save.disabled = true;
        try {
          await transport.botWrite({ bot: bot.id, path, content: editor.value });
          drafts.delete(key);
          if (generation !== request) return;
          if (empty) {
            entries = (await transport.botFiles({ bot: bot.id })).files || entries;
            renderTabs(path);
          }
          showNotice(status, `Saved ${path}.`);
        } catch (error) {
          if (generation === request) showNotice(status, String(error?.message || error), true);
        } finally {
          save.disabled = false;
        }
      });
      showNotice(status, data.readonly ? "Generated file · read only" : "");
      details.replaceChildren(editor, save, status);
      if (empty) editor.focus();
    } catch (error) {
      if (generation === request) showNotice(status, String(error?.message || error), true);
    }
  }

  noteForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const topic = noteName.value.trim().replace(/\.md$/, "");
    if (!topic || /[\\/]/.test(topic) || topic.includes("..")) {
      noteName.setCustomValidity("Use a single file name.");
      noteName.reportValidity();
      return;
    }
    noteForm.hidden = true;
    const path = `memory/${topic}.md`;
    show(path, !entries.some((entry) => entry.path === path));
  });
  noteName.addEventListener("input", () => noteName.setCustomValidity(""));
  loadEntries().catch((error) => details.replaceChildren(element("p", "error", String(error?.message || error))));
  return section;
}

function attentionSummary(bot, memberProjects, onProject, onTask) {
  const items = [];
  for (const project of memberProjects) {
    for (const entry of project.needsYou || []) {
      const reason = typeof entry === "string" ? entry : entry?.reason;
      if (entry?.bot === bot.id || reason === "ask") {
        const label = { ask: "Needs your answer", blocked: "Blocked terminal", attention: "Runtime attention" }[reason] || reason;
        items.push({ label: `#${project.number} ${project.title}`, detail: label, act: () => onProject(project.id) });
      }
    }
    for (const task of project.tasks || []) {
      for (const entry of task.needsYou || []) {
        const reason = typeof entry === "string" ? entry : entry?.reason;
        if (reason && reason !== "ask") {
          const label = { blocked: "Blocked terminal", attention: "Runtime attention" }[reason] || reason;
          items.push({ label: `#${task.number} ${task.title}`, detail: label, act: () => onTask?.(task.id) });
        }
      }
    }
  }
  const box = element("section", items.length ? "panel-box bot-attention attention-banner" : "panel-box bot-attention");
  box.append(element("h2", "section-title", "Active attention"));
  if (!items.length) {
    box.append(element("p", "muted", "No active attention items."));
    return box;
  }
  for (const item of items) {
    const row = control("", "task-row");
    row.append(element("span", "status-dot needs-you"), element("span", "task-row-title", item.label), element("span", "needs-you-badge", item.detail));
    row.addEventListener("click", item.act);
    box.append(row);
  }
  return box;
}

export function renderBotPage(bot, projects, { onRefresh, onProject, onTask }) {
  const page = element("section", "f6-canvas bot-page");
  if (!bot) return page;
  const memberProjects = projects.filter((project) => project.bots.some((member) => (member.id || member) === bot.id));
  page.append(element("h1", "room-title", bot.name), attentionSummary(bot, memberProjects, onProject, onTask), config(bot, onRefresh), files(bot));
  const membership = element("section", "panel-box");
  membership.append(element("h2", "section-title", "Projects"));
  for (const project of memberProjects) {
    const link = control(`#${project.number} ${project.title}`, "task-row");
    link.addEventListener("click", () => onProject(project.id));
    membership.append(link);
  }
  if (!memberProjects.length) membership.append(element("p", "muted", "No member Projects."));
  page.append(membership);
  return page;
}
