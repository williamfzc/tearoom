// New Task composer (Cmd/Ctrl+N): creates a child task Room under a Project,
// requires >= 1 Bot chosen via @, and offers Save as To do vs Assign.
import { initMentionInput } from "./mention.js";
import { transport } from "./transport.js";
import { element } from "./ui.js";

export function createTaskComposer(container, handlers) {
  let activeProject = null;
  let allBots = [];
  let selectedIds = [];
  let pendingKey = null;

  function render(project, bots) {
    activeProject = project;
    allBots = bots || [];
    selectedIds = [];
    pendingKey = null;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    const back = element("button", "parent-crumb", `← ${project.title}`);
    back.type = "button";
    back.addEventListener("click", () => handlers.onCancel(project.id));
    top.append(back, element("h1", "room-title", "New task"));
    head.append(top);

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    const form = document.createElement("form");
    form.className = "panel-box";
    form.autocomplete = "off";

    const titleIn = Object.assign(document.createElement("input"), {
      className: "text-input", placeholder: "Short task title (e.g. Build SQLite store)",
    });
    const chips = element("div", "chip-row");
    const promptWrap = element("div");
    promptWrap.style.position = "relative";
    const promptIn = Object.assign(document.createElement("textarea"), {
      className: "text-area", rows: 4,
      placeholder: "Describe the task and type @ to choose Bots (at least 1 required)…",
    });
    const mentionList = element("ul", "mention-options");
    mentionList.id = "new-task-mentions";
    mentionList.setAttribute("role", "listbox");
    mentionList.hidden = true;
    promptWrap.append(promptIn, mentionList);

    const pickBtn = element("button", "secondary", "@ Choose Bots");
    pickBtn.type = "button";
    const errEl = element("p", "error");
    errEl.hidden = true;

    const renderChips = () => {
      const botMap = new Map(allBots.map((b) => [b.id, b.name]));
      chips.replaceChildren(
        ...selectedIds.map((id) => {
          const c = element("button", "address-chip", `@${botMap.get(id) || id} ×`);
          c.type = "button";
          c.addEventListener("click", () => {
            selectedIds = selectedIds.filter((x) => x !== id);
            renderChips();
          });
          return c;
        }),
      );
    };

    const mentions = initMentionInput({
      input: promptIn,
      list: mentionList,
      candidates: () => allBots.map((b) => ({ name: b.name, note: b.purpose || "Bot" })),
      onChoose: (name) => {
        const bot = allBots.find((b) => b.name === name);
        if (bot && !selectedIds.includes(bot.id)) {
          selectedIds.push(bot.id);
          renderChips();
        }
      },
    });
    pickBtn.addEventListener("click", () => mentions.open());
    promptIn.addEventListener("keydown", (e) => {
      if (mentions.keydown(e)) return;
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
        e.preventDefault();
        submit(true);
      }
    });

    const todoBtn = element("button", "secondary", "Save as To do");
    todoBtn.type = "button";
    todoBtn.addEventListener("click", () => submit(false));
    const assignBtn = element("button", "primary", "Assign");
    assignBtn.type = "button";
    assignBtn.addEventListener("click", () => submit(true));

    const actions = element("div", "inline-form");
    actions.append(pickBtn, todoBtn, assignBtn);
    form.append(
      element("span", "field-label", "Title"), titleIn,
      element("span", "field-label", "Assigned Bots (@)"), chips,
      element("span", "field-label", "Brief"), promptWrap,
      errEl, actions,
    );

    async function submit(assign) {
      errEl.hidden = true;
      const title = titleIn.value.trim();
      const body = promptIn.value.trim();
      if (!title) { errEl.textContent = "Title is required"; errEl.hidden = false; return; }
      if (!selectedIds.length) { errEl.textContent = "Choose at least one Bot via @"; errEl.hidden = false; return; }
      if (assign && !body) { errEl.textContent = "Brief is required when assigning"; errEl.hidden = false; return; }
      if (!pendingKey) pendingKey = `task-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
      todoBtn.disabled = true; assignBtn.disabled = true;
      try {
        const created = await transport.roomCreate({
          title,
          parent: activeProject.id,
          bots: selectedIds,
          coordinator: null,
          note: assign ? null : (body || null),
          assignText: assign ? body : null,
          idempotencyKey: assign ? pendingKey : null,
        });
        await handlers.onCreated(created.id);
      } catch (e) {
        errEl.textContent = String(e?.message || e);
        errEl.hidden = false;
      } finally {
        todoBtn.disabled = false; assignBtn.disabled = false;
      }
    }

    inner.append(form);
    scroll.append(inner);
    container.replaceChildren(head, scroll);
    titleIn.focus();
  }

  return { render };
}
