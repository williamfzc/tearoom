// Child Task Room view: Task + Comments layout with header, brief, roster pills, and overflow menu.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { transport } from "./transport.js";
import { avatarFill, copyText, element, roleStatus, stageLabel } from "./ui.js";

export function createRoomView(container, handlers) {
  let activeRoomId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;
  let errorText = "";

  function render(detail, records, snapshot) {
    const isNewRoom = activeRoomId !== detail.id;
    activeRoomId = detail.id;

    const head = element("header", "room-head");
    const top = element("div", "room-head-top");
    if (detail.parent) {
      const crumb = element("button", "parent-crumb", `← ${detail.parentTitle || detail.parent}`);
      crumb.type = "button";
      crumb.addEventListener("click", () => handlers.onOpenProject(detail.parent));
      top.append(crumb);
    }
    top.append(element("h1", "room-title", detail.title));
    const pill = element("span", "stage-pill", stageLabel(detail.progress, detail.waitingOn));
    pill.dataset.stage = detail.progress || "todo";
    top.append(pill);

    const actions = element("div", "head-actions");
    const stageBtn = element("button", "secondary", detail.progress === "delivered" ? "Reopen" : "Mark delivered");
    stageBtn.type = "button";
    stageBtn.addEventListener("click", () => toggleStage(detail));
    actions.append(stageBtn, buildMenu(detail));
    top.append(actions);

    const roster = element("div", "roster-strip");
    for (const member of detail.roster || []) {
      const btn = element("button", "roster-pill");
      btn.type = "button";
      btn.dataset.botId = member.id;
      const av = element("span", "avatar");
      avatarFill(av, member.name, true);
      const status = element("span", "roster-pill-status", "Checking…");
      status.dataset.botStatus = member.id;
      btn.append(av, element("span", "", member.name), status);
      btn.addEventListener("click", () => handlers.onOpenTerminal(detail.id, member.id, detail.roster));
      roster.append(btn);
    }
    head.append(top, roster);
    if (errorText) head.append(element("p", "error", errorText));

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    if (records.length) {
      const brief = element("div", "brief-card");
      const firstText = typeof records[0].content === "string"
        ? records[0].content
        : (records[0].content?.text || "");
      brief.append(element("div", "muted", "Task brief"), element("div", "", firstText));
      inner.append(brief);
    }
    const listHost = element("div");
    comments = createCommentList(listHost, { onJump: (seq) => comments.flash(seq), onOpenRoom: handlers.onOpenRoom });
    comments.render(records, detail, snapshot.bots);
    inner.append(listHost);
    scroll.append(inner);

    if (isNewRoom || !composer) {
      const composeHost = element("div");
      composer = createComposer(composeHost, {
        onSend: (payload) => handlers.onSend(detail.id, payload),
      });
      container.replaceChildren(head, scroll, composeHost);
    } else {
      container.replaceChildren(head, scroll, composer.el);
    }
    composer.setContext(detail, snapshot.bots);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
    refreshStatuses(detail, roster);
  }

  async function toggleStage(detail) {
    const next = detail.progress === "delivered" ? "reopened" : "delivered";
    const text = next === "delivered" ? "Marked delivered from desktop." : "Reopened from desktop.";
    try {
      await transport.sendMessage({ room: detail.id, text, to: [], author: null, replyTo: null, progress: next, idempotencyKey: null });
      errorText = "";
      await handlers.onRefresh();
    } catch (e) { errorText = String(e?.message || e); }
  }

  function buildMenu(detail) {
    const details = element("details", "overflow");
    const summary = document.createElement("summary");
    summary.textContent = "⋯";
    summary.setAttribute("aria-label", "Room actions");
    const menu = element("div", "overflow-items");

    const addItem = (label, fn) => {
      const b = element("button", "", label);
      b.type = "button";
      b.addEventListener("click", async () => { details.open = false; await fn(); });
      menu.append(b);
    };
    if (detail.deliverySeq) addItem("Latest handoff", () => comments?.flash(detail.deliverySeq));
    addItem("Copy room link", () => copyText(detail.copyLink || ""));
    addItem("Open Room files", () => transport.roomFilesOpen({ room: detail.id }));
    let armedDelete = false;
    const delBtn = element("button", "", "Delete task Room");
    delBtn.type = "button";
    delBtn.addEventListener("click", async () => {
      if (!armedDelete) { armedDelete = true; delBtn.textContent = "Confirm delete"; return; }
      details.open = false;
      await transport.roomDelete({ room: detail.id, confirm: true });
      await handlers.onRefresh();
    });
    menu.append(delBtn);
    details.append(summary, menu);
    return details;
  }

  async function refreshStatuses(detail, roster) {
    for (const member of detail.roster || []) {
      const label = roster.querySelector(`[data-bot-status="${member.id}"]`);
      if (!label) continue;
      try {
        const info = await transport.panelInfo({ room: detail.id, bot: member.id, includeContext: false });
        if (activeRoomId !== detail.id) return;
        const text = roleStatus(info);
        label.textContent = text;
        label.dataset.needsYou = String(text === "Needs you");
      } catch {
        label.textContent = "Status unavailable";
      }
    }
  }

  return {
    render,
    appendRecords: (records, detail, bots) => {
      if (comments && records.length) {
        comments.append(records, detail, bots);
        lastAfter = records[records.length - 1].seq;
      }
    },
    currentId: () => activeRoomId,
    lastAfter: () => lastAfter,
  };
}
