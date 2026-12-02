// Project management Room view: filtered task list + coordination comment stream + Participants.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { renderParticipantsPanel } from "./participants.js";
import { transport } from "./transport.js";
import { avatarFill, copyText, element, stageDotClass, stageLabel } from "./ui.js";

export function createProjectView(container, handlers) {
  let activeProjectId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;
  let taskFilter = "active";
  let showParticipants = false;
  let toastText = "";
  let errorText = "";

  function render(project, detail, records, snapshot) {
    const isNewRoom = activeProjectId !== project.id;
    activeProjectId = project.id;
    if (isNewRoom) { showParticipants = false; toastText = ""; errorText = ""; }

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    top.append(element("h1", "room-title", project.title), element("span", "stage-pill", "Project"));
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
      if (member.id === detail.coordinator) pill.append(element("span", "roster-pill-status", "Coordinator"));
      pill.addEventListener("click", () => handlers.onOpenTerminal(project.id, member.id, detail.roster));
      roster.append(pill);
    }
    head.append(top, roster);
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
    const activeCount = project.active.length;
    const historyCount = project.history.length;
    for (const [id, label] of [["active", `Active (${activeCount})`], ["delivered", `Delivered (${historyCount})`], ["all", `All (${activeCount + historyCount})`]]) {
      const btn = element("button", "filter-pill", label);
      btn.type = "button";
      btn.setAttribute("aria-pressed", String(taskFilter === id));
      btn.addEventListener("click", () => { taskFilter = id; render(project, detail, records, snapshot); });
      filterRow.append(btn);
    }
    if (project.counts.needsYou > 0) {
      filterRow.append(element("span", "needs-you-badge", `${project.counts.needsYou} Needs you`));
    }
    inner.append(filterRow);

    const visibleTasks = taskFilter === "active"
      ? project.active
      : taskFilter === "delivered"
        ? project.history
        : [...project.active, ...project.history];
    if (visibleTasks.length) {
      const list = element("div", "hairline-list");
      for (const task of visibleTasks) {
        const row = element("button", "hairline-row");
        row.type = "button";
        const main = element("div", "hairline-row-main");
        main.append(element("span", "hairline-row-title", task.title), element("span", "hairline-row-meta", stageLabel(task.progress, task.waitingOn)));
        row.append(element("span", stageDotClass(task.progress, task.needsYou)), main);
        if (task.needsYou) row.append(element("span", "needs-you-badge", "Needs you"));
        row.addEventListener("click", () => handlers.onOpenRoom(task.id));
        list.append(row);
      }
      inner.append(list);
    } else {
      const empty = element("div", "panel-box");
      empty.append(
        element("strong", "", taskFilter === "delivered" ? "No delivered tasks yet" : "No child tasks yet"),
        element("p", "helper-text", "Break work into child task Rooms so each deliverable keeps its own stream and clean Bot context."),
      );
      inner.append(empty);
    }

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
