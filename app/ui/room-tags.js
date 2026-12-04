// Inline Room tag strip/editor (L shortcut) and shared task filtering helper.
import { transport } from "./transport.js";
import { avatarFill, element, needsYouLabel, needsYouReasons, needsYouSummary, NEEDS_YOU_SHORT, relativeAge, stageDotClass, tagPill } from "./ui.js";

// Typed tag text per Room, so a poll-driven re-render cannot discard it.
const tagDrafts = new Map();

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
    closeBtn.addEventListener("click", () => { tagDrafts.delete(detail.id); onToggleEditor?.(false); });
    form.append(input, dl, closeBtn);
    input.value = tagDrafts.get(detail.id) || "";
    input.addEventListener("input", () => tagDrafts.set(detail.id, input.value));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const raw = input.value.trim();
      if (!raw) { tagDrafts.delete(detail.id); onToggleEditor?.(false); return; }
      const tags = raw.split(",").map((s) => s.trim()).filter(Boolean);
      try {
        await transport.roomUpdate({ room: detail.id, addTags: tags });
        tagDrafts.delete(detail.id);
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
    if (state.status === "needs_you" && !needsYouReasons(t).length) return false;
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

export function renderTaskRow(task, bots, onOpenRoom, { showParent = false, onTagClick = null, selected = false, showNeedsBadge = true } = {}) {
  const row = element("button", selected ? "hairline-row compact-row selected" : "hairline-row compact-row");
  row.type = "button";
  row.dataset.taskId = task.id;
  if (selected) row.setAttribute("aria-current", "true");
  const waitingTip = task.progress === "waiting" && task.waitingOn ? `Waiting: ${task.waitingOn}` : "";
  if (waitingTip) row.title = waitingTip;

  row.append(element("span", stageDotClass(task.progress, task.needsYou)));
  if (task.number) row.append(element("span", "task-num", `#${task.number}`));
  row.append(element("span", "hairline-row-title", task.title));

  if (showParent && task.parentTitle) {
    row.append(element("span", "row-context", task.parentTitle));
  } else if (task.progress === "waiting" && task.waitingOn) {
    row.append(element("span", "row-context", task.waitingOn));
  }

  const tagsWrap = element("span", "row-tags");
  for (const tag of (task.tags || []).slice(0, 3)) {
    const pill = tagPill(tag);
    if (onTagClick) {
      pill.classList.add("clickable");
      pill.title = `Filter by #${tag}`;
      pill.addEventListener("click", (e) => { e.stopPropagation(); onTagClick(tag); });
    }
    tagsWrap.append(pill);
  }
  if (tagsWrap.childElementCount) row.append(tagsWrap);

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
    if (roster.childElementCount) row.append(roster);
  }

  const reasons = needsYouReasons(task);
  if (reasons.length && showNeedsBadge) row.append(element("span", "needs-you-badge", needsYouLabel(reasons, NEEDS_YOU_SHORT)));
  else if (task.progress === "canceled") row.append(element("span", "row-context", "Canceled"));
  const age = relativeAge(task.updatedAt);
  if (age) row.append(element("span", "task-age", age));
  // Rows that need the owner carry a one-line reason; answering happens in the task.
  const summary = needsYouSummary(task);
  if (summary) {
    row.classList.add("has-attention");
    row.append(element("span", "row-needs-you", summary));
  }

  row.addEventListener("click", () => onOpenRoom?.(task.id));
  return row;
}

export function renderGroupedTasks(host, tasks, bots, onOpenRoom, {
  showParent = false,
  onTagClick = null,
  foldHistoryLimit = 5,
  expandedGroups = new Set(),
  onToggleExpand = null,
  selectedId = null,
} = {}) {
  host.replaceChildren();
  const groups = [
    ["needs_you", "Needs you", tasks.filter((t) => needsYouReasons(t).length)],
    ["in_progress", "Working", tasks.filter((t) => !needsYouReasons(t).length && t.progress === "in_progress")],
    ["waiting", "Waiting", tasks.filter((t) => !needsYouReasons(t).length && t.progress === "waiting")],
    ["todo", "To do", tasks.filter((t) => !needsYouReasons(t).length && t.progress === "todo")],
    ["delivered", "Delivered", tasks.filter((t) => !needsYouReasons(t).length && t.progress === "delivered")],
    ["canceled", "Canceled", tasks.filter((t) => !needsYouReasons(t).length && t.progress === "canceled")],
  ];
  let rendered = 0;
  for (const [id, label, list] of groups) {
    if (!list.length) continue;
    rendered += list.length;
    const isHistory = id === "delivered" || id === "canceled";
    const fold = isHistory && foldHistoryLimit > 0 && list.length > foldHistoryLimit && !expandedGroups.has(id);
    const slice = fold ? list.slice(0, foldHistoryLimit) : list;

    const section = element("div", id === "needs_you" ? "task-group attention" : "task-group");
    const heading = element("div", "group-heading");
    heading.append(element("span", `status-dot ${id === "needs_you" ? "needs-you" : id.replace("_", "-")}`), element("span", "", label), element("span", "group-count", String(list.length)));
    const cardList = element("div", "hairline-list");
    for (const t of slice) {
      cardList.append(renderTaskRow(t, bots, onOpenRoom, {
        showParent,
        onTagClick,
        selected: Boolean(selectedId && t.id === selectedId),
        showNeedsBadge: id !== "needs_you",
      }));
    }
    section.append(heading, cardList);

    if (fold) {
      const more = element("button", "fold-more-btn", `Show ${list.length - foldHistoryLimit} more`);
      more.type = "button";
      more.addEventListener("click", () => { expandedGroups.add(id); onToggleExpand?.(); });
      section.append(more);
    }
    host.append(section);
  }
  return rendered;
}
