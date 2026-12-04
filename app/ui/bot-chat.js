// A Bot's direct conversation with the owner: the Bot's own Room, outside every Project.
import { createCommentList } from "./comment-list.js";
import { createComposer } from "./composer.js";
import { renderDeliveryCard } from "./delivery-card.js";
import { transport } from "./transport.js";
import { element, needsYouSummary, needsYouReasons } from "./ui.js";

export function createBotChat() {
  let activeBotId = null;
  let roomId = null;
  let composer = null;
  let comments = null;
  let lastAfter = 0;
  let errorText = "";
  let current = null;
  let savedScroll = 0; // the reader's place; Bot-page renders move this host, which resets scrollTop
  let alertsKey = "";
  const alerts = element("div", "alerts-host");
  const host = document.createElement("div");
  host.className = "bot-chat";

  /// One line per task that waits for the owner; each is an entry into that task.
  function needsYouStrip(bot, handlers) {
    const waiting = (bot.tasks || []).filter((task) => needsYouReasons(task).length);
    if (!waiting.length) return null;
    const strip = element("div", "needs-you-strip");
    strip.setAttribute("role", "status");
    strip.append(element("strong", "", `Needs you (${waiting.length})`));
    for (const task of waiting.slice(0, 3)) {
      const row = Object.assign(
        element("button", "needs-you-row", `#${task.number} ${task.title} · ${needsYouSummary(task)}`),
        { type: "button", title: "Open this task" },
      );
      row.addEventListener("click", () => (handlers.onPeekRoom || handlers.onOpenRoom)?.(task.id));
      strip.append(row);
    }
    return strip;
  }

  async function render(bot, snapshot, handlers) {
    if (activeBotId !== bot.id) {
      roomId = null;
      composer = null;
      comments = null;
      lastAfter = 0;
      errorText = "";
      savedScroll = 0;
    }
    activeBotId = bot.id;
    current = { bot, snapshot, handlers };
    const rerender = () => render(bot, snapshot, handlers);

    const strip = needsYouStrip(bot, handlers);
    const scroll = element("div", "view-scroll");
    // A full re-render must not jump the conversation; the listener keeps the place.
    scroll.addEventListener("scroll", () => { savedScroll = scroll.scrollTop; });
    const inner = element("div", "view-inner");
    let detail = { id: null, roster: [{ id: bot.id }], openAsks: [] };
    let records = [];
    if (!bot.directRoom) {
      const empty = element("div", "panel-box");
      empty.append(
        element("strong", "", `Message @${bot.name}`),
        element("p", "muted", "A direct conversation stays between you and this Bot, outside every Project. Tearoom opens it on your first message."),
      );
      inner.append(empty);
    } else {
      roomId = bot.directRoom.id;
      const [roomDetail, recRes] = await Promise.all([
        transport.roomDetail({ room: roomId }),
        transport.roomRecords({ room: roomId, after: 0 }),
      ]);
      if (activeBotId !== bot.id) return;
      detail = roomDetail;
      records = recRes?.records || [];
      const listHost = element("div", "stream-host");
      comments = createCommentList(listHost, {
        onJump: (seq) => comments.flash(seq),
        onOpenRoom: handlers.onOpenRoom,
        onAnswer: (ask, text) => answer(detail, ask, text, rerender),
      });
      comments.render(records, detail, snapshot.bots);
      inner.append(listHost);
      lastAfter = records.length ? records[records.length - 1].seq : 0;
    }
    if (errorText) inner.append(element("p", "error", errorText));
    scroll.append(inner);

    if (!composer) {
      const composeHost = element("div", "chat-composer");
      composer = createComposer(composeHost, { fixedRecipient: true, onSend: (payload) => send(bot, handlers, payload) });
      composer.host = composeHost;
    }
    updateAlerts(detail, bot, handlers);
    scroll.prepend(alerts);
    host.replaceChildren(...(strip ? [strip] : []), scroll, composer.host);
    // The Bot page attaches this host only after render returns, so restore on the next frame.
    requestAnimationFrame(() => { scroll.scrollTop = savedScroll; });
    composer.setContext(detail, snapshot.bots, records);
  }

  /// The first message opens the direct Room; later ones go to the Room it names.
  async function send(bot, handlers, payload) {
    const target = roomId || (await transport.botDirectRoom({ bot: bot.id })).id;
    await handlers.onSend(target, payload);
  }

  function updateAlerts(detail, bot, handlers) {
    const deliveries = detail.unresolvedDeliveries || [];
    const blocked = needsYouReasons(detail).includes("blocked");
    const key = JSON.stringify([detail.id, deliveries, blocked]);
    if (key === alertsKey) return;
    alertsKey = key;
    alerts.replaceChildren(...deliveries.map((delivery) => renderDeliveryCard(detail, delivery, {
      botName: detail.roster.find((member) => member.id === delivery.botId)?.name || delivery.botId,
      onOpenTerminal: () => handlers.onOpenTerminal?.(detail.id, delivery.botId, detail.roster),
      onResolved: handlers.onRefresh,
    })));
    if (blocked) {
      const open = Object.assign(element("button", "secondary", `Open blocked terminal for @${bot.name}`), { type: "button" });
      open.addEventListener("click", () => handlers.onOpenTerminal?.(detail.id, bot.id, detail.roster));
      alerts.append(open);
    }
  }

  async function answer(detail, ask, text, rerender) {
    try {
      await transport.sendMessage({
        room: detail.id, text, to: [ask.author], author: null, replyTo: `${detail.id}#${ask.seq}`, progress: null, idempotencyKey: null,
      });
      errorText = "";
      await current?.handlers.onRefresh?.();
    } catch (err) {
      errorText = String(err?.message || err);
      rerender();
    }
  }

  /// Pick up new Records and newly opened tasks between full refreshes.
  async function poll(bot, snapshot) {
    if (!current || current.bot.id !== bot?.id) return;
    if (!roomId && bot.directRoom) return render(bot, snapshot, current.handlers);
    if (!roomId || !comments) return;
    const [detail, recRes] = await Promise.all([
      transport.roomDetail({ room: roomId }),
      transport.roomRecords({ room: roomId, after: lastAfter }),
    ]);
    if (activeBotId !== bot.id) return;
    updateAlerts(detail, bot, current.handlers);
    if (recRes?.records?.length) {
      comments.append(recRes.records, detail, snapshot.bots);
      lastAfter = recRes.records[recRes.records.length - 1].seq;
    }
  }

  return { host, render, poll, currentId: () => activeBotId };
}
