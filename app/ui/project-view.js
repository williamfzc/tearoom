// Project management Room view: filtered task list + coordination comment stream + Participants.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { renderParticipantsPanel } from "./participants.js";
import { filterTaskList, renderGroupedTasks, renderTagStrip } from "./room-tags.js";
import { transport } from "./transport.js";
import { avatarFill, cliBadgeNode, copyText, element, inlineTitleNode, taskStateKey } from "./ui.js";

export function createProjectView(container, handlers) {
  let activeProjectId = null;
  let activeTab = "tasks"; // "tasks" | "thread"
  let selectedTaskId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;
  let filter = { status: "active", tag: "", bot: "", query: "" };
  let showParticipants = false;
  let showTagEditor = false;
  let expandedGroups = new Set();
  let toastText = "";
  let errorText = "";
  let searchInputEl = null;
  let tasksKey = "";

  function render(project, detail, records, snapshot) {
    const isNewRoom = activeProjectId !== project.id;
    const keptScroll = isNewRoom ? 0 : (container.querySelector(".view-scroll")?.scrollTop || 0);
    activeProjectId = project.id;
    tasksKey = taskStateKey(project.active.concat(project.history));
    if (isNewRoom) { activeTab = "tasks"; showParticipants = false; showTagEditor = false; expandedGroups = new Set(); toastText = ""; errorText = ""; }

    const head = element("header", "room-head");
    head.setAttribute("data-tauri-drag-region", "");
    const top = element("div", "room-head-top");
    top.append(
      inlineTitleNode({
        title: project.title,
        number: detail.number,
        ariaLabel: "Edit project title",
        onSave: async (title) => {
          try { await transport.roomUpdate({ room: detail.id, title }); await handlers.onRefresh?.(); }
          catch (err) { errorText = String(err?.message || err); render(project, detail, records, snapshot); }
        },
      }),
    );
    const tabs = element("div", "head-tabs");
    tabs.setAttribute("role", "tablist");
    for (const [id, label] of [["tasks", "Tasks"], ["thread", records.length ? `Thread (${records.length})` : "Thread"]]) {
      const b = element("button", "tab-btn", label);
      b.type = "button";
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", String(activeTab === id));
      b.addEventListener("click", () => { activeTab = id; render(project, detail, records, snapshot); });
      tabs.append(b);
    }
    top.append(tabs);
    if (project.ownerAskSeq) {
      const askBtn = element("button", "needs-you-badge", "@you");
      askBtn.type = "button";
      askBtn.title = "Jump to @you mention";
      askBtn.addEventListener("click", () => { activeTab = "thread"; render(project, detail, records, snapshot); comments?.flash(project.ownerAskSeq); });
      top.append(askBtn);
    }
    const actions = element("div", "head-actions");
    const partBtn = element("button", "secondary", "Participants");
    partBtn.type = "button";
    partBtn.setAttribute("aria-expanded", String(showParticipants));
    partBtn.addEventListener("click", () => { showParticipants = !showParticipants; render(project, detail, records, snapshot); });
    const newTaskBtn = element("button", "primary", "+ New task");
    newTaskBtn.type = "button";
    newTaskBtn.addEventListener("click", () => handlers.onNewTask(project.id));
    actions.append(partBtn, newTaskBtn, buildMenu(detail));
    top.append(actions);

    const roster = element("div", "roster-strip");
    for (const member of detail.roster || []) {
      const pill = element("button", "roster-pill");
      pill.type = "button";
      pill.title = "Open live Bot terminal";
      const av = element("span", "avatar");
      avatarFill(av, member.name, true);
      pill.append(av, element("span", "", member.name));
      const badge = cliBadgeNode(member.cliBadge);
      if (badge) pill.append(badge);
      if (member.id === detail.coordinator) pill.append(element("span", "roster-pill-status", "Coordinator"));
      pill.addEventListener("click", () => handlers.onOpenTerminal(project.id, member.id, detail.roster));
      roster.append(pill);
    }
    head.append(top, roster, renderTagStrip(detail, {
      openEditor: showTagEditor,
      onToggleEditor: (next) => { showTagEditor = next; render(project, detail, records, snapshot); },
      onChanged: () => handlers.onRefresh?.(),
      onError: (msg) => { errorText = msg; render(project, detail, records, snapshot); },
    }));
    if (toastText) head.append(element("p", "helper-text", toastText));
    if (errorText) head.append(element("p", "error", errorText));

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    if (showParticipants) {
      inner.append(renderParticipantsPanel(detail, snapshot.bots, {
        allowCoordinator: true,
        onChanged: () => handlers.onRefresh?.(),
        onClose: () => { showParticipants = false; render(project, detail, records, snapshot); },
      }));
    }

    const filterRow = element("div", "filter-bar");
    const summaryCounts = [
      ["active", `Active (${project.active.length})`],
      ["needs_you", `Needs you (${project.counts.needsYou})`],
      ["in_progress", `In progress (${project.counts.inProgress})`],
      ["waiting", `Waiting (${project.counts.waiting})`],
      ["todo", `To do (${project.counts.todo})`],
      ["delivered", `Delivered (${project.counts.delivered})`],
      ["canceled", `Canceled (${project.counts.canceled || 0})`],
      ["all", `All (${project.active.length + project.history.length})`],
    ];
    for (const [id, label] of summaryCounts) {
      if (id !== "active" && id !== "all" && id !== "delivered" && /\(0\)$/.test(label)) continue;
      const btn = element("button", "filter-pill", label);
      btn.type = "button";
      btn.setAttribute("aria-pressed", String(filter.status === id));
      btn.addEventListener("click", () => { filter.status = id; render(project, detail, records, snapshot); });
      filterRow.append(btn);
    }

    const controlsRow = element("div", "filter-bar");
    const allTags = [...new Set([...(snapshot.workspaceTags || []), ...project.active.concat(project.history).flatMap((t) => t.tags || [])])].sort();
    if (allTags.length) {
      const tagSel = document.createElement("select");
      tagSel.className = "filter-select";
      tagSel.setAttribute("aria-label", "Filter by tag");
      tagSel.append(Object.assign(document.createElement("option"), { value: "", textContent: "All tags" }));
      for (const tg of allTags) tagSel.append(Object.assign(document.createElement("option"), { value: tg, textContent: `#${tg}`, selected: filter.tag === tg }));
      tagSel.addEventListener("change", () => { filter.tag = tagSel.value; render(project, detail, records, snapshot); });
      controlsRow.append(tagSel);
    }
    if ((detail.roster || []).length > 1) {
      const botSel = document.createElement("select");
      botSel.className = "filter-select";
      botSel.setAttribute("aria-label", "Filter by Bot");
      botSel.append(Object.assign(document.createElement("option"), { value: "", textContent: "All Bots" }));
      for (const m of detail.roster) botSel.append(Object.assign(document.createElement("option"), { value: m.id, textContent: `@${m.name}`, selected: filter.bot === m.id }));
      botSel.addEventListener("change", () => { filter.bot = botSel.value; render(project, detail, records, snapshot); });
      controlsRow.append(botSel);
    }
    searchInputEl = Object.assign(document.createElement("input"), {
      className: "filter-search", placeholder: "Filter by #number, title, or tag (/)…", value: filter.query,
    });
    const listHost = element("div", "task-groups-host");
    searchInputEl.addEventListener("input", () => { filter.query = searchInputEl.value; renderTaskListHost(listHost, project, detail, records, snapshot); });
    controlsRow.append(searchInputEl);
    if (filter.tag || filter.bot || filter.query || filter.status !== "active") {
      const resetBtn = element("button", "reply-jump", "Reset");
      resetBtn.type = "button";
      resetBtn.addEventListener("click", () => { filter = { status: "active", tag: "", bot: "", query: "" }; render(project, detail, records, snapshot); });
      controlsRow.append(resetBtn);
    }

    if (activeTab === "tasks") {
      inner.append(filterRow, controlsRow, listHost);
      renderTaskListHost(listHost, project, detail, records, snapshot);
    } else {
      const threadWrap = element("div");
      threadWrap.style.display = "flex";
      threadWrap.style.flexDirection = "column";
      threadWrap.style.gap = "10px";
      comments = createCommentList(threadWrap, {
        onJump: (seq) => comments.flash(seq),
        onOpenRoom: handlers.onPeekRoom || handlers.onOpenRoom,
        onOpenRecord: handlers.onOpenRecord,
        onAnswer: async (ask, text) => {
          try {
            await handlers.onSend(project.id, { text, to: [ask.author], replyTo: `${detail.id}#${ask.seq}` });
          } catch (error) {
            errorText = String(error?.message || error);
            render(project, detail, records, snapshot);
          }
        },
      });
      comments.render(records, detail, snapshot.bots);
      inner.append(threadWrap);
    }
    scroll.append(inner);

    if (isNewRoom || !composer) {
      const composeHost = element("div");
      composer = createComposer(composeHost, {
        onSend: async (payload) => {
          activeTab = "thread";
          await handlers.onSend(project.id, payload);
        },
      });
      container.replaceChildren(head, scroll, composeHost);
    } else {
      container.replaceChildren(head, scroll, composer.el);
    }
    composer.setContext(detail, snapshot.bots, records);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
    const scrolled = container.querySelector(".view-scroll");
    if (scrolled) scrolled.scrollTop = keptScroll;
  }

  function renderTaskListHost(listHost, project, detail, records, snapshot) {
    const allTasks = [...project.active, ...project.history];
    const visibleTasks = filterTaskList(allTasks, filter, snapshot.bots);
    if (visibleTasks.length) {
      renderGroupedTasks(listHost, visibleTasks, snapshot.bots, handlers.onPeekRoom || handlers.onOpenRoom, {
        selectedId: selectedTaskId,
        onTagClick: (tag) => {
          filter.tag = filter.tag === tag ? "" : tag;
          render(project, detail, records, snapshot);
        },
        foldHistoryLimit: filter.query ? 0 : 5,
        expandedGroups,
        onToggleExpand: () => renderTaskListHost(listHost, project, detail, records, snapshot),
      });
      return;
    }
    const empty = element("div", "panel-box");
    empty.append(
      element("strong", "", allTasks.length ? "No tasks match these filters" : "No child tasks yet"),
      element("p", "helper-text", allTasks.length ? "Press Esc or Reset to clear filters." : "Use + New task to dispatch work to your Bots."),
    );
    listHost.replaceChildren(empty);
  }

  function buildMenu(detail) {
    const details = element("details", "overflow");
    const summary = document.createElement("summary");
    summary.textContent = "⋯";
    summary.setAttribute("aria-label", "Project actions");
    const menu = element("div", "overflow-items");
    const addItem = (label, fn, cls = "") => {
      const b = element("button", cls, label);
      b.type = "button";
      b.addEventListener("click", async () => { details.open = false; await fn(); });
      menu.append(b);
    };
    addItem("Copy room link", async () => {
      await copyText(detail.copyLink || "");
      toastText = "Copied CLI room link.";
      setTimeout(() => { toastText = ""; }, 2000);
    });
    addItem("Open Room files", () => transport.roomFilesOpen({ room: detail.id }));
    let armedDelete = false;
    const delBtn = element("button", "danger-item", "Delete project");
    delBtn.type = "button";
    delBtn.addEventListener("click", async () => {
      if (!armedDelete) { armedDelete = true; delBtn.textContent = "Confirm delete"; return; }
      details.open = false;
      try { await transport.roomDelete({ room: detail.id, confirm: true }); await handlers.onRefresh?.(); }
      catch (e) { errorText = String(e?.message || e); }
    });
    menu.append(delBtn);
    details.append(summary, menu);
    return details;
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

  return {
    render,
    setSelectedTask,
    focusFilter: () => { activeTab = "tasks"; searchInputEl?.focus(); searchInputEl?.select(); },
    clearFilters: () => { filter = { status: "active", tag: "", bot: "", query: "" }; handlers.onRefresh?.(); },
    toggleTags: () => { showTagEditor = !showTagEditor; handlers.onRefresh?.(); },
    appendRecords: (records, detail, bots) => {
      if (comments && records.length) {
        comments.append(records, detail, bots);
        lastAfter = records[records.length - 1].seq;
      }
    },
    currentId: () => activeProjectId,
    lastAfter: () => lastAfter,
    tasksChanged: (project) => taskStateKey(project.active.concat(project.history)) !== tasksKey,
    isEditing: () => Boolean(container.querySelector("input:focus, textarea:focus")),
  };
}
