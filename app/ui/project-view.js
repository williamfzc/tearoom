// Project management Room view: status-grouped task overview + coordination comment stream.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { avatarFill, element, stageLabel } from "./ui.js";

export function createProjectView(container, handlers) {
  let activeProjectId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;

  function render(project, detail, records, snapshot) {
    const isNewRoom = activeProjectId !== project.id;
    activeProjectId = project.id;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    top.append(element("h1", "room-title", project.title));
    const actions = element("div", "head-actions");
    const newTaskBtn = element("button", "primary", "+ New task");
    newTaskBtn.type = "button";
    newTaskBtn.addEventListener("click", () => handlers.onNewTask(project.id));
    actions.append(newTaskBtn);
    top.append(actions);

    const roster = element("div", "roster-strip");
    for (const member of detail.roster || []) {
      const pill = element("button", "roster-pill");
      pill.type = "button";
      const av = element("span", "avatar");
      avatarFill(av, member.name, true);
      const label = member.id === detail.coordinator ? `${member.name} (Coordinator)` : member.name;
      pill.append(av, element("span", "", label));
      pill.addEventListener("click", () => handlers.onOpenTerminal(project.id, member.id, detail.roster));
      roster.append(pill);
    }
    head.append(top, roster);

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");

    const counts = element("div", "summary-grid");
    for (const [k, v] of [
      ["Needs you", project.counts.needsYou],
      ["In progress", project.counts.inProgress],
      ["Waiting", project.counts.waiting],
      ["To do", project.counts.todo],
      ["Delivered", project.counts.delivered],
    ]) {
      counts.append(element("span", "summary-chip", `${k}: ${v}`));
    }
    inner.append(counts);

    for (const task of project.active) {
      const row = element("button", "task-row-card");
      row.type = "button";
      const left = element("div");
      left.append(element("strong", "", task.title), element("div", "muted", stageLabel(task.progress, task.waitingOn)));
      row.append(left);
      if (task.needsYou) row.append(element("span", "needs-you-badge", "Needs you"));
      row.addEventListener("click", () => handlers.onOpenRoom(task.id));
      inner.append(row);
    }

    const threadWrap = element("div");
    comments = createCommentList(threadWrap, { onJump: (seq) => comments.flash(seq), onOpenRoom: handlers.onOpenRoom });
    comments.render(records, detail, snapshot.bots);
    inner.append(element("h3", "", "Coordination thread"), threadWrap);
    scroll.append(inner);

    if (isNewRoom || !composer) {
      const composeHost = element("div");
      composer = createComposer(composeHost, {
        onSend: (payload) => handlers.onSend(project.id, payload),
      });
      container.replaceChildren(head, scroll, composeHost);
    } else {
      container.replaceChildren(head, scroll, composer.el);
    }
    composer.setContext(detail, snapshot.bots);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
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
