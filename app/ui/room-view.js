// Child Task Room view: current state, Needs-you surfaces, brief + activity stream, inline title/tags, Duplicate.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { renderDeliveryCard } from "./delivery-card.js";
import { isPreviewableFile, renderPreviewTrigger } from "./media-preview.js";
import { renderParticipantsPanel } from "./participants.js";
import { buildRoomMenu } from "./room-menu.js";
import { renderTagStrip } from "./room-tags.js";
import { buildStagePrompt, buildStatusMenu, recordStage } from "./task-status.js";
import { blockedBanner, createStateLine, deliveredSummary, needsYouChip } from "./task-summary.js";
import { transport } from "./transport.js";
import { avatarFill, cliBadgeNode, element, inlineTitleNode, needsYouLabel, needsYouReasons, roleStatus } from "./ui.js";

const nameOf = (id, ...lists) => lists.flat().find((b) => b?.id === id)?.name || id;

export function createRoomView(container, handlers) {
  let activeRoomId = null;
  let lastAfter = 0;
  let comments = null;
  let composer = null;
  let showParticipants = false;
  let showTagEditor = false;
  let promptMode = null; // "waiting" | "cancel" | null
  let promptDraft = ""; // the typed reason, kept so a re-render cannot discard it
  let errorText = "";
  let noticeText = "";
  let stream = [];
  let lastSnapshot = null;
  let stateSig = "";
  let refreshPanels = null;

/// What the header and banners show; a change re-renders the whole view.
const signatureOf = (detail) => JSON.stringify([
  detail.needsYou, detail.progress, detail.waitingOn, detail.deliverySeq,
  detail.unresolvedDeliveries, detail.openAsks, detail.files, detail.roster, detail.title, detail.tags,
]);

  function render(detail, records, snapshot) {
    const isNewRoom = activeRoomId !== detail.id;
    const keptScroll = isNewRoom ? 0 : (container.querySelector(".view-scroll")?.scrollTop || 0);
    activeRoomId = detail.id;
    stream = records;
    lastSnapshot = snapshot;
    stateSig = signatureOf(detail);
    const rerender = () => render(detail, records, snapshot);
    if (isNewRoom) { showParticipants = false; showTagEditor = false; promptMode = null; promptDraft = ""; errorText = ""; noticeText = ""; }

    const peekMode = Boolean(handlers.peekMode);
    const roster = detail.roster || [];
    const bots = snapshot.bots || [];
    const fail = (msg) => { errorText = msg; rerender(); };
    const record = (progress, reason = "") =>
      recordStage(detail, progress, reason, () => handlers.onRefresh?.(), fail);
    const chooseStage = (stage) => {
      if (stage === "waiting" || stage === "cancel") { promptMode = stage; rerender(); return; }
      record(stage);
    };
    const statusMenu = buildStatusMenu(detail, chooseStage);
    const menu = () => buildRoomMenu(detail, records, {
      peekMode,
      onParticipants: () => { showParticipants = !showParticipants; rerender(); },
      onJump: (seq) => comments?.flash(seq),
      onDuplicate: (d, recs) => handlers.onDuplicateTask?.(d, recs),
      onCopied: () => { noticeText = "Copied CLI room link."; rerender(); },
      onError: fail,
      onDeleted: () => handlers.onRefresh(),
    });

    const termBtn = Object.assign(element("button", "peek-icon-btn bordered mono", ">_"), { type: "button", title: "Open Bot terminal" });
    termBtn.setAttribute("aria-label", "Open Bot terminal");
    if (needsYouReasons(detail).length) termBtn.append(element("span", "attention-dot"));
    termBtn.addEventListener("click", () => {
      const target = detail.unresolvedDeliveries?.[0]?.botId || roster[0]?.id;
      if (target) handlers.onOpenTerminal(detail.id, target, roster);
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
      peekActs.append(termBtn, expandBtn, menu(), closeBtn);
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
        catch (err) { errorText = String(err?.message || err); rerender(); }
      },
    }));
    const chip = needsYouChip(detail) || element("span", "needs-you-badge");
    chip.hidden = !needsYouReasons(detail).length;
    top.append(chip);

    if (!peekMode) {
      const actions = element("div", "head-actions");
      const partBtn = element("button", "secondary", "Participants");
      partBtn.type = "button";
      partBtn.setAttribute("aria-expanded", String(showParticipants));
      partBtn.addEventListener("click", () => { showParticipants = !showParticipants; rerender(); });
      actions.append(statusMenu, partBtn, termBtn, menu());
      top.append(actions);
    }

    const rosterEl = element("div", "roster-strip");
    for (const member of roster) {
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
      btn.addEventListener("click", () => handlers.onOpenTerminal(detail.id, member.id, roster));
      rosterEl.append(btn);
    }
    const stateLine = createStateLine(detail, records, bots, (seq) => comments?.flash(seq));
    const activityBar = element("div", "live-activity-strip");
    activityBar.hidden = true;
    head.append(top, rosterEl, stateLine.el, activityBar, renderTagStrip(detail, {
      openEditor: showTagEditor,
      onToggleEditor: (next) => { showTagEditor = next; rerender(); },
      onChanged: () => handlers.onRefresh?.(),
      onError: (msg) => { errorText = msg; rerender(); },
    }));
    if (noticeText) head.append(element("p", "helper-text", noticeText));
    if (errorText) head.append(element("p", "error", errorText));

    const scroll = element("div", "view-scroll");
    const inner = element("div", "view-inner");
    const alertHost = element("div", "alerts-host");
    inner.append(alertHost);
    for (const delivery of detail.unresolvedDeliveries || []) {
      inner.append(renderDeliveryCard(detail, delivery, {
        botName: nameOf(delivery.botId, roster, bots),
        onOpenTerminal: () => handlers.onOpenTerminal(detail.id, delivery.botId, roster),
        onResolved: () => handlers.onRefresh?.(),
      }));
    }
    const summary = deliveredSummary(detail, records, bots, {
      onReopen: () => record("reopened"),
      onReply: (botId) => composer?.replyTo(botId),
      onJump: (seq) => comments?.flash(seq),
    });
    if (summary) inner.append(summary);

    if (showParticipants) {
      inner.append(renderParticipantsPanel(detail, bots, {
        allowCoordinator: false,
        onChanged: () => handlers.onRefresh?.(),
        onClose: () => { showParticipants = false; rerender(); },
      }));
    }
    if (promptMode) {
      const mode = promptMode;
      inner.append(buildStagePrompt(mode, {
        draft: promptDraft,
        onDraft: (text) => { promptDraft = text; },
        onBack: () => { promptMode = null; promptDraft = ""; rerender(); },
        onSubmit: (reason) => { promptMode = null; promptDraft = ""; record(mode === "cancel" ? "canceled" : "waiting", reason); },
      }));
    }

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

    const listHost = element("div", "stream-host");
    comments = createCommentList(listHost, {
      onJump: (seq) => comments.flash(seq),
      onOpenRoom: handlers.onOpenRoom,
      onOpenRecord: handlers.onOpenRecord,
      // Answering references the ask, so only that ask clears, and wakes its Bot.
      onAnswer: (ask, text) => answerAsk(detail, ask, text, fail),
      markFirstAsBrief: true,
    });
    comments.render(records, detail, bots);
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
    composer.setContext(detail, bots, records);
    lastAfter = records.length ? records[records.length - 1].seq : 0;
    const scrolled = container.querySelector(".view-scroll");
    if (scrolled) scrolled.scrollTop = keptScroll;
    refreshPanels = () => refreshStatuses(detail, rosterEl, activityBar, stateLine, alertHost, chip);
    refreshPanels();
  }

  async function answerAsk(detail, ask, text, fail) {
    try {
      await transport.sendMessage({
        room: detail.id, text, to: [ask.author], author: null, replyTo: `${detail.id}#${ask.seq}`, progress: null, idempotencyKey: null,
      });
      await handlers.onRefresh?.();
    } catch (err) { fail(String(err?.message || err)); }
  }

  async function refreshStatuses(detail, roster, activityBar, stateLine, alertHost, chip) {
    const activeLines = [];
    const panels = new Map();
    const blocked = new Map();
    await Promise.all((detail.roster || []).map(async (member) => {
      const pill = roster.querySelector(`[data-bot-id="${member.id}"]`);
      const label = roster.querySelector(`[data-bot-status="${member.id}"]`);
      if (!label) return;
      try {
        const info = await transport.panelInfo({ room: detail.id, bot: member.id, includeContext: false });
        if (activeRoomId !== detail.id) return;
        const text = roleStatus(info);
        panels.set(member.id, { name: member.name, label: text });
        if (text === "Needs you" && info.live && (info.status === "blocked" || info.status === "error")) {
          blocked.set(member.id, { id: member.id, name: member.name, status: info.status, report: String(info.activity || info.reason || "") });
        }
        label.textContent = text;
        label.dataset.needsYou = String(text === "Needs you");
        label.dataset.working = String(text === "Working");
        pill?.querySelector(".avatar")?.classList.toggle("working", text === "Working");
        if (!blocked.has(member.id) && info?.live && (info.status === "working" || info.status === "blocked") && info.activity) {
          activeLines.push({ name: member.name, status: info.status, activity: String(info.activity).slice(0, 96) });
        }
      } catch { label.textContent = "Status unavailable"; }
    }));
    if (activeRoomId !== detail.id) return;
    const reasons = needsYouReasons(detail).filter((reason) => reason !== "blocked");
    if (blocked.size || (panels.size !== detail.roster.length && needsYouReasons(detail).includes("blocked"))) reasons.push("blocked");
    chip.hidden = !reasons.length;
    chip.textContent = `Needs you · ${needsYouLabel(reasons)}`;
    stateLine.setPanels((detail.roster || []).filter((m) => !blocked.has(m.id)).map((m) => panels.get(m.id) || { name: m.name, label: "Status unavailable" }));
    const banners = [...blocked.values()].map((member) =>
      blockedBanner(member, (botId) => handlers.onOpenTerminal(detail.id, botId, detail.roster)));
    alertHost.replaceChildren(...banners);
    alertHost.hidden = banners.length === 0;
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
    appendRecords: (newRecords, detail, bots) => {
      if (!comments || activeRoomId !== detail.id) return;
      const fresh = (newRecords || []).filter((r) => r.seq > lastAfter);
      if (signatureOf(detail) !== stateSig || fresh.length) {
        if (!container.querySelector("input:focus, textarea:focus, .delivery-card :focus:not(:disabled)")) {
          return render(detail, stream.concat(fresh), lastSnapshot);
        }
      }
      return refreshPanels?.();
    },
    flash: (seq) => comments?.flash(seq),
    currentId: () => activeRoomId,
    lastAfter: () => lastAfter,
  };
}
