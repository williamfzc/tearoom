// Project management Room view: filtered task list + coordination comment stream + Participants.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { renderParticipantsPanel } from "./participants.js";
import { filterTaskList, renderGroupedTasks, renderTagStrip } from "./room-tags.js";
import { transport } from "./transport.js";
import { avatarFill, cliBadgeNode, copyText, element, inlineTitleNode } from "./ui.js";

export function createProjectView(container, handlers) {
  let activeProjectId = null;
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

  function render(project, detail, records, snapshot) {
    const isNewRoom = activeProjectId !== project.id;
    activeProjectId = project.id;
    if (isNewRoom) { showParticipants = false; showTagEditor = false; expandedGroups = new Set(); toastText = ""; errorText = ""; }

    const head = element("header", "room-head");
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
      element("span", "stage-pill", "Project"),
    );
    if (project.ownerAskSeq) {
      const askBtn = element("button", "needs-you-badge", "Needs you · @owner");
      askBtn.type = "button";
      askBtn.addEventListener("click", () => comments?.flash(project.ownerAskSeq));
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

    inner.append(filterRow, controlsRow, listHost);
    renderTaskListHost(listHost, project, detail, records, snapshot);

    const threadWrap = element("div");
    comments = createCommentList(threadWrap, { onJump: (seq) => comments.flash(seq), onOpenRoom: handlers.onOpenRoom });
    comments.render(records, detail, snapshot.bots);
    inner.append(
      element("h3", "section-heading", "Coordination thread"),
      element("p", "helper-text", "Discuss direction here. Child task Delivered and Reopened events arrive automatically."),
      threadWrap,
    );
    scroll.append(inner);

    if (isNewRoom || !composer) {
      const composeHost = element("div");
      composer = createComposer(composeHost, { onSend: (payload) => handlers.onSend(project.id, payload) });
      container.replaceChildren(head, scroll, composeHost);
    } else {
      container.replaceChildren(head, scroll, composer.el);
    }
    composer.setContext(detail, snapshot.bots);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
  }

  function renderTaskListHost(listHost, project, detail, records, snapshot) {
    const allTasks = [...project.active, ...project.history];
    const visibleTasks = filterTaskList(allTasks, filter, snapshot.bots);
    if (visibleTasks.length) {
      renderGroupedTasks(listHost, visibleTasks, snapshot.bots, handlers.onOpenRoom, {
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
      element("p", "helper-text", allTasks.length ? "Press Esc or Reset to clear filters." : "Break work into child task Rooms so each deliverable keeps its own stream and clean Bot context."),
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

  return {
    render,
    focusFilter: () => { searchInputEl?.focus(); searchInputEl?.select(); },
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
  };
}
