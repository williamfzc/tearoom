// Coordinates browser pairing, workspace navigation, and phone actions.
import { beginOperation, endOperation, operationKey, request } from "./api.js";
import { createView, editableFocused } from "./view.js";

const state = {
  mode: "loading",
  screen: "home",
  workspace: null,
  detail: null,
  selectedId: "",
  notice: null,
  drafts: Object.create(null),
  pollTimer: null,
};
let navigationEpoch = 0;
const render = createView(document.getElementById("app"), state, {
  answer, back, loadProject, loadTask, logout, refresh, saveStatus, setNotice, submitRecord,
});

function setNotice(message, success) {
  state.notice = message ? { message, success: Boolean(success) } : null;
}

async function loadSession() {
  try {
    const session = await request("/api/session");
    if (session.paired) {
      state.mode = "app";
      await loadWorkspace();
    } else {
      state.mode = "connect";
      render();
    }
  } catch (error) {
    state.mode = "connect";
    setNotice(error.message);
    render();
  }
}

async function loadWorkspace(navigateHome) {
  state.workspace = await request("/api/workspace");
  if (navigateHome !== false) {
    state.screen = "home";
    state.detail = null;
    setNotice(null);
  }
  render();
  startPolling();
}

async function loadProject(id, silent) {
  const epoch = ++navigationEpoch;
  const detail = await request(`/api/project/${encodeURIComponent(id)}`);
  if (epoch !== navigationEpoch) return;
  state.detail = detail;
  state.selectedId = id;
  state.screen = "project";
  if (!silent) setNotice(null);
  render();
}

async function loadTask(id, silent) {
  const epoch = ++navigationEpoch;
  const detail = await request(`/api/task/${encodeURIComponent(id)}`);
  if (epoch !== navigationEpoch) return;
  state.detail = detail;
  state.selectedId = id;
  state.screen = "task";
  if (!silent) setNotice(null);
  render();
}

async function refresh() {
  try {
    if (state.screen === "home") await loadWorkspace();
    else if (state.screen === "project") await loadProject(state.selectedId, true);
    else await loadTask(state.selectedId, true);
  } catch (error) {
    if (error.status === 401 || error.status === 503) {
      disconnect();
    }
    setNotice(error.message);
    render();
  }
}

function startPolling() {
  clearInterval(state.pollTimer);
  state.pollTimer = setInterval(() => {
    if (state.mode === "app" && !editableFocused()) refresh();
  }, 8000);
}

async function pair(token) {
  try {
    const result = await request("/api/pair", {
      method: "POST",
      body: JSON.stringify({ token }),
    });
    if (result && result.paired) {
      state.mode = "app";
      await loadWorkspace();
    } else {
      state.mode = "connect";
      setNotice("Could not connect this phone. Generate a new invitation on the desktop.");
      render();
    }
  } catch (error) {
    state.mode = "connect";
    setNotice(error.message);
    render();
  }
}

async function logout() {
  try {
    await request("/api/logout", { method: "POST", body: "{}" });
    disconnect();
    setNotice("This phone is disconnected.", true);
    render();
  } catch (error) {
    setNotice(error.message);
    render();
  }
}

function disconnect() {
  clearInterval(state.pollTimer);
  navigationEpoch += 1;
  state.mode = "connect";
  state.workspace = null;
  state.detail = null;
  state.drafts = Object.create(null);
}

function projectRecipients() {
  const bots = state.workspace && Array.isArray(state.workspace.bots) ? state.workspace.bots : [];
  return bots
    .filter((bot) => bot.directProjectId === state.selectedId)
    .map((bot) => bot.id)
    .filter(Boolean);
}

function askRecipient(seq) {
  if (!state.detail || !Array.isArray(state.detail.asks)) return [];
  const ask = state.detail.asks.find((item) => String(item.seq) === String(seq));
  return ask && ask.author ? [ask.author] : [];
}

async function submitRecord(kind, id, form) {
  const editor = form.querySelector("textarea");
  const message = editor.value.trim();
  if (!message) return;
  const recipients = kind === "project" ? projectRecipients() : [];
  const payload = kind === "project"
    ? { project: id, text: message, ...(recipients.length ? { to: recipients } : {}) }
    : { task: id, text: message };
  const operation = operationKey(kind === "project" ? "message" : "note", payload);
  if (!beginOperation(operation.signature)) return;
  const button = form.querySelector("button[type=submit]");
  button.disabled = true;
  try {
    const endpoint = kind === "project" ? "/api/messages" : "/api/notes";
    const result = await request(endpoint, {
      method: "POST",
      body: JSON.stringify({ ...payload, key: operation.key }),
    });
    endOperation(operation.signature, true);
    if (editor.value.trim() === message) {
      state.drafts[`${kind}:${id}`] = "";
      editor.value = "";
    }
    setNotice(result.warning || (kind === "project" ? "Message sent." : "Note saved."), !result.warning);
    if (kind === "project") await loadProject(id, true);
    else await loadTask(id, true);
  } catch (error) {
    endOperation(operation.signature, false);
    setNotice(error.message);
    render();
  }
}

async function answer(kind, id, seq, answerText, button) {
  const recipients = askRecipient(seq);
  const payload = kind === "project"
    ? { project: id, text: answerText, replyTo: Number(seq), ...(recipients.length ? { to: recipients } : {}) }
    : { task: id, text: answerText, replyTo: Number(seq), ...(recipients.length ? { to: recipients } : {}) };
  const operation = operationKey(`${kind}-answer`, payload);
  if (!beginOperation(operation.signature)) return;
  button.disabled = true;
  try {
    const endpoint = kind === "project" ? "/api/messages" : "/api/notes";
    const result = await request(endpoint, {
      method: "POST",
      body: JSON.stringify({ ...payload, key: operation.key }),
    });
    endOperation(operation.signature, true);
    state.drafts[`answer:${kind}:${seq}`] = "";
    setNotice(result.warning || "Answer sent.", !result.warning);
    if (kind === "project") await loadProject(id, true);
    else await loadTask(id, true);
  } catch (error) {
    endOperation(operation.signature, false);
    setNotice(error.message);
    render();
  }
}

async function saveStatus(taskId) {
  const select = document.querySelector('[data-action="status-select"]');
  const reason = document.querySelector('[data-preserve="status-reason"]');
  if (!select) return;
  const payload = {
    task: taskId,
    set: state.drafts[`statusSet:${taskId}`] || select.value,
    text: reason ? reason.value.trim() : "",
  };
  const operation = operationKey("status", payload);
  if (!beginOperation(operation.signature)) return;
  const button = document.querySelector('[data-action="save-status"]');
  if (button) button.disabled = true;
  try {
    await request("/api/status", {
      method: "POST",
      body: JSON.stringify({ ...payload, key: operation.key }),
    });
    endOperation(operation.signature, true);
    state.drafts.statusReason = "";
    delete state.drafts[`statusSet:${taskId}`];
    setNotice("Task status updated.", true);
    await loadTask(taskId, true);
    await loadWorkspace(false);
  } catch (error) {
    endOperation(operation.signature, false);
    setNotice(error.message);
    render();
  }
}

function back() {
  navigationEpoch += 1;
  state.screen = "home";
  state.detail = null;
  setNotice(null);
  render();
}

function consumeInvite() {
  const fragment = new URLSearchParams(location.hash.replace(/^#/, ""));
  const inviteToken = fragment.get("invite");
  if (!inviteToken) return false;
  history.replaceState(null, "", `${location.pathname}${location.search}`);
  pair(inviteToken);
  return true;
}

window.addEventListener("hashchange", consumeInvite);
if (!consumeInvite()) loadSession();
