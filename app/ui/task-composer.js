// New Task composer (Cmd/Ctrl+N or Duplicate): optional title, tags with workspace hints, CLI badges, Save as To do vs Assign.
import { initMentionInput } from "./mention.js";
import { transport } from "./transport.js";
import { cliBadgeNode, element } from "./ui.js";

export function createTaskComposer(container, handlers) {
  let activeProject = null;
  let allBots = [];
  let selectedIds = [];
  let pendingKey = null;

  function render(project, bots, prefill = null, workspaceTags = []) {
    activeProject = project;
    allBots = bots || [];
    selectedIds = Array.isArray(prefill?.bots) ? [...prefill.bots] : [];
    pendingKey = null;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    const back = element("button", "parent-crumb", `← ${project.title}`);
    back.type = "button";
    back.addEventListener("click", () => handlers.onCancel(project.id));
    top.append(back, element("h1", "room-title", prefill ? "Duplicate task" : "New task"));
    head.append(top);

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    const form = document.createElement("form");
    form.className = "panel-box";
    form.autocomplete = "off";

    const titleIn = Object.assign(document.createElement("input"), {
      className: "text-input",
      name: "task_title",
      autocomplete: "off",
      value: prefill?.title || "",
      placeholder: "Optional short title (auto-derived from brief if left blank)…",
    });
    const tagsIn = Object.assign(document.createElement("input"), {
      className: "text-input",
      name: "task_tags",
      autocomplete: "off",
      value: Array.isArray(prefill?.tags) ? prefill.tags.join(", ") : "",
      placeholder: "Comma-separated tags (e.g. backend, urgent)…",
    });
    if (workspaceTags.length) {
      tagsIn.setAttribute("list", "task-workspace-tags");
      const dl = document.createElement("datalist");
      dl.id = "task-workspace-tags";
      for (const tg of workspaceTags) dl.append(Object.assign(document.createElement("option"), { value: tg }));
      form.append(dl);
    }

    const botToggles = element("div", "chip-row");
    const promptWrap = element("div");
    promptWrap.style.position = "relative";
    const promptIn = Object.assign(document.createElement("textarea"), {
      className: "text-area",
      name: "task_brief",
      rows: 5,
      value: prefill?.note || "",
      placeholder: "Describe the goal and acceptance criteria. Type @ to add a Bot…",
    });
    const mentionList = element("ul", "mention-options");
    mentionList.id = "new-task-mentions";
    mentionList.setAttribute("role", "listbox");
    mentionList.hidden = true;
    promptWrap.append(promptIn, mentionList);

    const errEl = element("p", "error");
    errEl.setAttribute("role", "alert");
    errEl.hidden = true;

    const syncBotToggles = () => {
      botToggles.replaceChildren(
        ...allBots.map((bot) => {
          const active = selectedIds.includes(bot.id);
          const pill = element("button", "toggle-pill");
          pill.type = "button";
          pill.setAttribute("aria-pressed", String(active));
          pill.title = bot.purpose || "Bot";
          pill.append(element("span", "", `@${bot.name}`));
          const badge = cliBadgeNode(bot.cliBadge);
          if (badge) pill.append(badge);
          pill.addEventListener("click", () => {
            selectedIds = active ? selectedIds.filter((x) => x !== bot.id) : [...selectedIds, bot.id];
            syncBotToggles();
          });
          return pill;
        }),
      );
    };
    syncBotToggles();

    const mentions = initMentionInput({
      input: promptIn,
      list: mentionList,
      candidates: () => allBots.map((b) => ({ name: b.name, note: b.purpose || "Bot" })),
      onChoose: (name) => {
        const bot = allBots.find((b) => b.name === name);
        if (bot && !selectedIds.includes(bot.id)) {
          selectedIds.push(bot.id);
          syncBotToggles();
        }
      },
    });
    promptIn.addEventListener("keydown", (e) => {
      if (mentions.keydown(e)) return;
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
        e.preventDefault();
        submit(true);
      }
    });

    const todoBtn = element("button", "secondary", "Save as To do");
    todoBtn.type = "button";
    todoBtn.title = "Creates the task Room without waking any Bot";
    todoBtn.addEventListener("click", () => submit(false));
    const assignBtn = element("button", "primary", "Assign");
    assignBtn.type = "button";
    assignBtn.title = "Sends the first addressed assignment and starts work";
    assignBtn.addEventListener("click", () => submit(true));

    const actions = element("div", "inline-form");
    actions.append(assignBtn, todoBtn);
    const help = element(
      "p",
      "helper-text",
      "Leave title blank to derive one from the brief. Assign wakes selected Bots immediately; Save as To do keeps the task quiet.",
    );
    form.append(
      element("span", "field-label", "Title (optional)"), titleIn,
      element("span", "field-label", "Tags (optional)"), tagsIn,
      element("span", "field-label", "Assign to (select at least one Bot or type @ below)"), botToggles,
      element("span", "field-label", "Task brief"), promptWrap,
      help, errEl, actions,
    );

    async function submit(assign) {
      errEl.hidden = true;
      const title = titleIn.value.trim();
      const body = promptIn.value.trim();
      const tags = tagsIn.value.split(",").map((s) => s.trim()).filter(Boolean);
      if (!selectedIds.length) { errEl.textContent = "Select at least one Bot to staff this task."; errEl.hidden = false; return; }
      if (!title && !body) { errEl.textContent = "Enter a title or a brief."; errEl.hidden = false; promptIn.focus(); return; }
      if (assign && !body) { errEl.textContent = "Write a brief before assigning, or use Save as To do."; errEl.hidden = false; promptIn.focus(); return; }
      if (!pendingKey) pendingKey = `task-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
      todoBtn.disabled = true; assignBtn.disabled = true;
      assignBtn.textContent = assign ? "Assigning…" : "Assign";
      try {
        const created = await transport.roomCreate({
          title: title || null,
          parent: activeProject.id,
          bots: selectedIds,
          coordinator: null,
          tags,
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
        assignBtn.textContent = "Assign";
      }
    }

    inner.append(form);
    scroll.append(inner);
    container.replaceChildren(head, scroll);
    (prefill?.note ? promptIn : titleIn).focus();
  }

  return { render };
}
