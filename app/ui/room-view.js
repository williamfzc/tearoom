// Child Task Room view: Task brief + activity stream, inline title/tags, media previews, Duplicate, Cancel.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { isPreviewableFile, renderPreviewTrigger } from "./media-preview.js";
import { renderParticipantsPanel } from "./participants.js";
import { renderTagStrip } from "./room-tags.js";
import { transport } from "./transport.js";
import { avatarFill, cliBadgeNode, copyText, element, inlineTitleNode, roleStatus, stageLabel } from "./ui.js";

export function createRoomView(container, handlers) {
  let activeRoomId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;
  let showParticipants = false;
  let showTagEditor = false;
  let promptMode = null; // "waiting" | "cancel" | null
  let errorText = "";
  let noticeText = "";

  function render(detail, records, snapshot) {
    const isNewRoom = activeRoomId !== detail.id;
    activeRoomId = detail.id;
    if (isNewRoom) { showParticipants = false; showTagEditor = false; promptMode = null; errorText = ""; noticeText = ""; }

    const peekMode = Boolean(handlers.peekMode);
    const statusMenu = buildStatusMenu(detail, records, snapshot);

    const termBtn = Object.assign(element("button", "peek-icon-btn bordered mono", ">_"), { type: "button", title: "Open Bot terminal" });
    termBtn.setAttribute("aria-label", "Open Bot terminal");
    if (detail.needsYou) termBtn.append(element("span", "attention-dot"));
    termBtn.addEventListener("click", () => {
      const target = detail.unresolvedDeliveries?.[0]?.botId || detail.roster?.[0]?.id;
      if (target) handlers.onOpenTerminal(detail.id, target, detail.roster);
    });

    let peekBar = null;
    if (peekMode) {
      peekBar = element("div", "peek-head");
      const peekActs = element("div", "peek-head-actions");
      const expandBtn = Object.assign(element("button", "peek-icon-btn", "⤢"), { type: "button", title: "Expand to full view" });
      expandBtn.setAttribute("aria-label", "Expand task");
      expandBtn.addEventListener("click", () => handlers.onExpandRoom?.(detail.id));
      const closeBtn = Object.assign(element("button", "peek-icon-btn", "×"), { type: "button", title: "Close side peek (Esc)" });
      closeBtn.setAttribute("aria-label", "Close side peek");
      closeBtn.addEventListener("click", () => handlers.onClosePeek?.());
      peekActs.append(termBtn, expandBtn, buildMenu(detail, records, snapshot), closeBtn);
      peekBar.append(statusMenu, peekActs);
    }

    const head = element("header", "room-head");
    if (!peekMode) head.setAttribute("data-tauri-drag-region", "");
    const top = element("div", "room-head-top");
    if (detail.parent && !peekMode) {
      const crumb = element("button", "parent-crumb", `← ${detail.parentTitle || detail.parent}`);
      crumb.type = "button";
      crumb.addEventListener("click", () => handlers.onOpenProject(detail.parent));
      top.append(crumb);
    }
    top.append(inlineTitleNode({
      title: detail.title,
      number: detail.number,
      ariaLabel: "Edit task title",
      onSave: async (title) => {
        try { await transport.roomUpdate({ room: detail.id, title }); await handlers.onRefresh?.(); }
        catch (err) { errorText = String(err?.message || err); render(detail, records, snapshot); }
      },
    }));

    if (!peekMode) {
      const actions = element("div", "head-actions");
      const partBtn = element("button", "secondary", "Participants");
      partBtn.type = "button";
      partBtn.setAttribute("aria-expanded", String(showParticipants));
      partBtn.addEventListener("click", () => { showParticipants = !showParticipants; render(detail, records, snapshot); });
      actions.append(statusMenu, partBtn, termBtn, buildMenu(detail, records, snapshot));
      top.append(actions);
    }

    const roster = element("div", "roster-strip");
    for (const member of detail.roster || []) {
      const btn = element("button", "roster-pill");
      btn.type = "button";
      btn.dataset.botId = member.id;
      btn.title = "Open live Bot terminal";
      const av = element("span", "avatar");
      avatarFill(av, member.name, true);
      const status = element("span", "roster-pill-status", "Checking…");
      status.dataset.botStatus = member.id;
      btn.append(av, element("span", "", member.name));
      const badge = cliBadgeNode(member.cliBadge);
      if (badge) btn.append(badge);
      btn.append(status);
      btn.addEventListener("click", () => handlers.onOpenTerminal(detail.id, member.id, detail.roster));
      roster.append(btn);
    }
    const activityBar = element("div", "live-activity-strip");
    activityBar.hidden = true;
    head.append(top, roster, activityBar, renderTagStrip(detail, {
      openEditor: showTagEditor,
      onToggleEditor: (next) => { showTagEditor = next; render(detail, records, snapshot); },
      onChanged: () => handlers.onRefresh?.(),
      onError: (msg) => { errorText = msg; render(detail, records, snapshot); },
    }));
    if (noticeText) head.append(element("p", "helper-text", noticeText));
    if (errorText) head.append(element("p", "error", errorText));

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");

    if (detail.unresolvedDeliveries?.length) {
      const first = detail.unresolvedDeliveries[0];
      const botName = (detail.roster || []).find((b) => b.id === first.botId)?.name
        || (snapshot.bots || []).find((b) => b.id === first.botId)?.name
        || first.botId;
      const banner = element("div", "status-banner");
      banner.append(element("span", "", `Needs you: delivery #${first.seq} for @${botName} is uncertain (${first.error || "check terminal"}).`));
      const openBtn = element("button", "secondary", "Open terminal");
      openBtn.type = "button";
      openBtn.addEventListener("click", () => handlers.onOpenTerminal(detail.id, first.botId, detail.roster));
      banner.append(openBtn);
      inner.append(banner);
    }

    if (showParticipants) {
      inner.append(renderParticipantsPanel(detail, snapshot.bots, {
        allowCoordinator: false,
        onChanged: () => handlers.onRefresh?.(),
        onClose: () => { showParticipants = false; render(detail, records, snapshot); },
      }));
    }
    if (promptMode) inner.append(buildStagePromptBox(detail, records, snapshot));

    if (detail.files?.length) {
      const strip = element("div", "files-strip");
      const previewHost = element("div", "room-preview-host");
      previewHost.hidden = true;
      strip.append(element("span", "", "Room files:"));
      for (const f of detail.files.slice(0, 8)) {
        if (isPreviewableFile(f)) strip.append(renderPreviewTrigger(detail.id, f, { slot: previewHost }));
        else strip.append(element("span", "file-chip", f));
      }
      if (detail.files.length > 8) strip.append(element("span", "muted", `+${detail.files.length - 8} more`));
      inner.append(strip, previewHost);
    }

    const listHost = element("div");
    listHost.style.display = "flex";
    listHost.style.flexDirection = "column";
    listHost.style.gap = "10px";
    comments = createCommentList(listHost, {
      onJump: (seq) => comments.flash(seq),
      onOpenRoom: handlers.onOpenRoom,
      onReplyBot: (botId) => composer?.replyTo(botId),
      markFirstAsBrief: true,
    });
    comments.render(records, detail, snapshot.bots);
    inner.append(listHost);
    scroll.append(inner);

    const children = peekBar ? [peekBar, head, scroll] : [head, scroll];
    if (isNewRoom || !composer) {
      const composeHost = element("div");
      composer = createComposer(composeHost, { onSend: (payload) => handlers.onSend(detail.id, payload) });
      container.replaceChildren(...children, composeHost);
    } else {
      container.replaceChildren(...children, composer.el);
    }
    composer.setContext(detail, snapshot.bots, records);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
    refreshStatuses(detail, roster, activityBar);
  }

  function buildStagePromptBox(detail, records, snapshot) {
    const isCancel = promptMode === "cancel";
    const box = element("form", "panel-box");
    const reasonIn = Object.assign(document.createElement("input"), {
      className: "text-input",
      placeholder: isCancel ? "Why is this task being canceled?" : "What external condition is this waiting on?",
    });
    const save = Object.assign(element("button", isCancel ? "danger-btn" : "primary", isCancel ? "Confirm cancel task" : "Mark waiting"), { type: "submit" });
    const cancel = Object.assign(element("button", "secondary", "Back"), { type: "button" });
    cancel.addEventListener("click", () => { promptMode = null; render(detail, records, snapshot); });
    const row = element("div", "inline-form");
    row.append(save, cancel);
    box.append(element("span", "field-label", isCancel ? "Cancel reason" : "Waiting reason"), reasonIn, row);
    box.addEventListener("submit", async (e) => {
      e.preventDefault();
      const text = reasonIn.value.trim() || (isCancel ? "Canceled from desktop." : "");
      if (!text) return;
      try {
        await transport.sendMessage({ room: detail.id, text, to: [], author: null, replyTo: null, progress: isCancel ? "canceled" : "waiting", idempotencyKey: null });
        promptMode = null;
        await handlers.onRefresh();
      } catch (err) { errorText = String(err?.message || err); render(detail, records, snapshot); }
    });
    return box;
  }

  async function toggleStage(detail) {
    const reopen = detail.progress === "delivered" || detail.progress === "canceled";
    try {
      await transport.sendMessage({ room: detail.id, text: reopen ? "Reopened from desktop." : "Marked delivered from desktop.", to: [], author: null, replyTo: null, progress: reopen ? "reopened" : "delivered", idempotencyKey: null });
      errorText = "";
      await handlers.onRefresh();
    } catch (e) { errorText = String(e?.message || e); }
  }

  function buildStatusMenu(detail, records, snapshot) {
    const details = element("details", "overflow status-menu");
    const summary = Object.assign(document.createElement("summary"), { className: "status-trigger" });
    summary.dataset.stage = detail.progress || "todo";
    summary.setAttribute("aria-label", "Change task status");
    summary.append(element("span", `status-dot ${(detail.progress || "todo").replace("_", "-")}`), element("span", "", stageLabel(detail.progress, detail.waitingOn)), element("span", "status-caret", "▾"));
    const menu = element("div", "overflow-items status-items");
    const addOpt = (label, fn, cls = "") => {
      const b = Object.assign(element("button", cls, label), { type: "button" });
      b.addEventListener("click", async () => { details.open = false; await fn(); });
      menu.append(b);
    };
    if (detail.progress === "delivered" || detail.progress === "canceled") addOpt("↺ Reopen task", () => toggleStage(detail));
    else {
      addOpt("✓ Mark delivered", () => toggleStage(detail));
      addOpt("◷ Mark waiting…", () => { promptMode = "waiting"; render(detail, records, snapshot); });
      addOpt("⊘ Cancel task…", () => { promptMode = "cancel"; render(detail, records, snapshot); }, "danger-item");
    }
    details.append(summary, menu);
    return details;
  }

  function buildMenu(detail, records, snapshot) {
    const details = element("details", "overflow");
    const summary = Object.assign(document.createElement("summary"), { textContent: "⋯" });
    summary.setAttribute("aria-label", "Room actions");
    const menu = element("div", "overflow-items");
    const addItem = (label, fn) => {
      const b = Object.assign(element("button", "", label), { type: "button" });
      b.addEventListener("click", async () => { details.open = false; await fn(); });
      menu.append(b);
    };
    if (handlers.peekMode) addItem("Participants…", () => { showParticipants = !showParticipants; render(detail, records, snapshot); });
    if (detail.deliverySeq) addItem("Latest handoff", () => comments?.flash(detail.deliverySeq));
    addItem("Duplicate as sibling task", () => handlers.onDuplicateTask?.(detail, records));
    addItem("Copy room link", async () => { await copyText(detail.copyLink || ""); noticeText = "Copied CLI room link."; render(detail, records, snapshot); });
    addItem("Open Room files", () => transport.roomFilesOpen({ room: detail.id }));
    let armedDelete = false;
    const delBtn = Object.assign(element("button", "danger-item", "Delete task Room"), { type: "button" });
    delBtn.addEventListener("click", async () => {
      if (!armedDelete) { armedDelete = true; delBtn.textContent = "Confirm delete"; return; }
      details.open = false;
      try { await transport.roomDelete({ room: detail.id, confirm: true }); await handlers.onRefresh(); }
      catch (e) { errorText = String(e?.message || e); render(detail, records, snapshot); }
    });
    menu.append(delBtn);
    details.append(summary, menu);
    return details;
  }

  async function refreshStatuses(detail, roster, activityBar) {
    const activeLines = [];
    await Promise.all((detail.roster || []).map(async (member) => {
      const pill = roster.querySelector(`[data-bot-id="${member.id}"]`);
      const label = roster.querySelector(`[data-bot-status="${member.id}"]`);
      if (!label) return;
      try {
        const info = await transport.panelInfo({ room: detail.id, bot: member.id, includeContext: false });
        if (activeRoomId !== detail.id) return;
        const text = roleStatus(info);
        label.textContent = text;
        label.dataset.needsYou = String(text === "Needs you");
        label.dataset.working = String(text === "Working");
        pill?.querySelector(".avatar")?.classList.toggle("working", text === "Working");
        if (info?.live && (info.status === "working" || info.status === "blocked") && info.activity) {
          activeLines.push({ name: member.name, status: info.status, activity: String(info.activity).slice(0, 96) });
        }
      } catch { label.textContent = "Status unavailable"; }
    }));
    if (!activityBar || activeRoomId !== detail.id) return;
    activityBar.hidden = !activeLines.length;
    if (!activeLines.length) return;
    activityBar.replaceChildren(...activeLines.map((item) => {
      const chip = element("span", "live-activity-item");
      chip.append(element("span", `status-dot ${item.status === "blocked" ? "needs-you" : "in-progress"}`), element("strong", "", `@${item.name}`), element("span", "muted", item.activity));
      return chip;
    }));
  }

  return {
    render,
    toggleTags: () => { showTagEditor = !showTagEditor; handlers.onRefresh?.(); },
    appendRecords: (records, detail, bots) => {
      if (comments && records.length) { comments.append(records, detail, bots); lastAfter = records[records.length - 1].seq; }
    },
    currentId: () => activeRoomId,
    lastAfter: () => lastAfter,
  };
}
