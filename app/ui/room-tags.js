// Inline Room tag strip/editor (L shortcut) and shared task filtering helper.
import { transport } from "./transport.js";
import { avatarFill, element, relativeAge, stageDotClass, stageLabel, tagPill } from "./ui.js";

export function renderTagStrip(detail, { onChanged, onError, openEditor = false, onToggleEditor }) {
  const wrap = element("div", "tag-strip");
  const current = new Set(detail.tags || []);
  for (const tag of detail.tags || []) {
    wrap.append(tagPill(tag, {
      onRemove: async () => {
        try {
          await transport.roomUpdate({ room: detail.id, removeTags: [tag] });
          await onChanged?.();
        } catch (err) { onError?.(String(err?.message || err)); }
      },
    }));
  }

  const addBtn = element("button", "tag-add-btn", "+ Tag");
  addBtn.type = "button";
  addBtn.title = "Edit tags (L)";
  addBtn.setAttribute("aria-expanded", String(openEditor));
  addBtn.addEventListener("click", () => onToggleEditor?.(!openEditor));
  wrap.append(addBtn);

  if (openEditor) {
    const form = element("form", "tag-editor");
    const input = Object.assign(document.createElement("input"), {
      className: "tag-input", placeholder: "Add tag (Enter)…", autocomplete: "off", spellcheck: false,
    });
    const listId = `tags-${detail.id.slice(0, 8)}`;
    input.setAttribute("list", listId);
    const dl = document.createElement("datalist");
    dl.id = listId;
    for (const wt of detail.workspaceTags || []) {
      if (!current.has(wt)) dl.append(Object.assign(document.createElement("option"), { value: wt }));
    }
    const closeBtn = element("button", "secondary", "Done");
    closeBtn.type = "button";
    closeBtn.addEventListener("click", () => onToggleEditor?.(false));
    form.append(input, dl, closeBtn);
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const raw = input.value.trim();
      if (!raw) { onToggleEditor?.(false); return; }
      const tags = raw.split(",").map((s) => s.trim()).filter(Boolean);
      try {
        await transport.roomUpdate({ room: detail.id, addTags: tags });
        input.value = "";
        await onChanged?.();
      } catch (err) { onError?.(String(err?.message || err)); }
    });
    wrap.append(form);
    queueMicrotask(() => input.focus());
  }
  return wrap;
}

export function filterTaskList(tasks, state, bots = []) {
  const kw = String(state.query || "").trim().toLowerCase();
  const botMap = new Map((bots || []).map((b) => [b.id, b.name.toLowerCase()]));
  return (tasks || []).filter((t) => {
    if (state.status === "needs_you" && !t.needsYou) return false;
    else if (state.status === "active" && (t.progress === "delivered" || t.progress === "canceled")) return false;
    else if (state.status !== "all" && state.status !== "active" && state.status !== "needs_you" && t.progress !== state.status) return false;
    if (state.tag && !(t.tags || []).includes(state.tag)) return false;
    if (state.bot && !(t.roster || []).includes(state.bot)) return false;
    if (kw) {
      const num = t.number ? `#${t.number}` : "";
      const rosterNames = (t.roster || []).map((id) => botMap.get(id) || id).join(" ");
      const hay = `${num} ${t.title} ${(t.tags || []).join(" ")} ${rosterNames} ${t.waitingOn || ""}`.toLowerCase();
      if (!hay.includes(kw)) return false;
    }
    return true;
  });
}

export function renderTaskRow(task, bots, onOpenRoom, { showParent = false } = {}) {
  const row = element("button", "hairline-row");
  row.type = "button";
  const main = element("div", "hairline-row-main");
  const topLine = element("div", "hairline-row-top");
  if (task.number) topLine.append(element("span", "task-num", `#${task.number}`));
  topLine.append(element("span", "hairline-row-title", task.title));
  const age = relativeAge(task.updatedAt);
  if (age) topLine.append(element("span", "task-age", age));
  main.append(topLine);

  const meta = element("div", "hairline-row-meta");
  const prefix = showParent ? `${task.parentTitle || "Project"} · ` : "";
  meta.append(element("span", "", `${prefix}${stageLabel(task.progress, task.waitingOn)}`));
  for (const tag of (task.tags || []).slice(0, 4)) meta.append(tagPill(tag));
  if (bots?.length) {
    const botMap = new Map(bots.map((b) => [b.id, b]));
    const roster = element("span", "row-roster");
    for (const id of (task.roster || []).slice(0, 3)) {
      const bot = botMap.get(id);
      const av = element("span", "avatar avatar-xs");
      avatarFill(av, bot?.name || id, true);
      av.title = bot?.cliBadge ? `${bot.name} (${bot.cliBadge})` : (bot?.name || id);
      roster.append(av);
    }
    if (roster.childElementCount) meta.append(roster);
  }
  main.append(meta);

  row.append(element("span", stageDotClass(task.progress, task.needsYou)), main);
  if (task.needsYou) row.append(element("span", "needs-you-badge", "Needs you"));
  row.addEventListener("click", () => onOpenRoom?.(task.id));
  return row;
}
