// The transport seam: how this UI reaches Tearoom. The desktop face talks to
// the Tauri commands (Store reads in-process, sends through the CLI); the
// remote face talks to the LAN service on the paired Mac over fetch
// (docs/reference/lan-face.md). Both return the same payload shapes, so the
// renderers stay face-agnostic. This is the only module that touches
// window.__TAURI__; the phone face never calls the panel methods.

const REMOTE_KEY = "tearoom.remote";
const REQUEST_TIMEOUT_MS = 10_000;
const newKey = () => crypto.randomUUID?.() ?? Array.from(
  crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0"),
).join("");

function isRemote() {
  try {
    if (localStorage.getItem(REMOTE_KEY)) return true;
  } catch {
    /* storage refused; fall through to the platform check */
  }
  return /iPhone|iPad|iPod/i.test(navigator.userAgent);
}

function desktop() {
  const { invoke, Channel } = window.__TAURI__.core;
  const pending = new Map();
  return {
    kind: "desktop",
    capabilities: { terminal: true, pick: true, remove: true, create: true },
    async listWorkspaces() {
      return invoke("workspaces");
    },
    async pickWorkspace(allowNew = false) {
      return invoke("workspace_pick", { allowNew });
    },
    async openWorkspace(root) { return invoke("workspace_open", { root }); },
    async createTask(request) { return invoke("create_task", request); },
    async pickTaskDirectory() { return invoke("task_pick_directory"); },
    async bindTaskDirectory(request) { return invoke("task_bind_directory", request); },
    async openTaskDirectory(room) { return invoke("task_open_directory", { room }); },
    async taskWorktrees(directory) { return invoke("task_worktrees", { directory }); },
    async createTaskWorktree(request) { return invoke("task_create_worktree", request); },
    async updateRoomRoles(request) {
      return invoke("update_room_roles", request);
    },
    async availableAgents() {
      return invoke("available_agents");
    },
    async bootstrapAgents() {
      return invoke("bootstrap_agents");
    },
    async saveProjectRole(request) {
      return invoke("save_project_role", request);
    },
    async updateProjectRole(request) {
      return invoke("update_project_role", request);
    },
    async records(root, room, after) {
      return invoke("room_records", { root, room, after });
    },
    async send({ root, room, text, to, author, roomProgress }) {
      const identity = JSON.stringify([root, room, text, to, author, roomProgress]);
      const idempotencyKey = pending.get(identity) ?? newKey();
      pending.set(identity, idempotencyKey);
      const result = await invoke("send_message", { root, room, text, to, author, roomProgress, idempotencyKey });
      if (pending.get(identity) === idempotencyKey) pending.delete(identity);
      return result;
    },
    async deleteRoom({ root, room, confirm }) {
      return invoke("delete_room", { root, room, confirm });
    },
    async panelInfo(request) {
      return invoke("panel_info", request);
    },
    // Attaches a panel viewer and delivers the framed stream to the drawer:
    // `{ t: "data", d }` PTY bytes and `{ t: "close", reason }`. Returns the
    // session id the write/resize/detach calls below address.
    async attachPanel({ onData, onClose, ...request }) {
      const channel = new Channel();
      channel.onmessage = (message) => (message.t === "close" ? onClose : onData)?.(message);
      return invoke("attach_panel", { ...request, on: channel });
    },
    async terminalWrite(request) { return invoke("terminal_write", request); },
    async terminalResize(request) { return invoke("terminal_resize", request); },
    async detachPanel(request) { return invoke("detach_panel", request); },
  };
}

function remote() {
  const saved = () => {
    try {
      return JSON.parse(localStorage.getItem(REMOTE_KEY) || "null");
    } catch {
      return null;
    }
  };

  async function request(url, options, networkMessage) {
    const controller = new AbortController();
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      controller.abort();
    }, REQUEST_TIMEOUT_MS);
    try {
      const response = await fetch(url, { ...options, signal: controller.signal });
      let body = null;
      if (response.status !== 204) {
        try {
          body = await response.json();
        } catch (error) {
          if (timedOut || error?.name === "AbortError") throw error;
        }
      }
      return { response, body };
    } catch (error) {
      const message = timedOut || error?.name === "AbortError"
        ? "The Mac did not respond in time. Check that both devices are on the same network and the service is running."
        : networkMessage;
      const failure = new Error(message);
      // A timeout or network failure may hide a saved record or a failed response write.
      failure.uncertain = true;
      throw failure;
    } finally {
      clearTimeout(timer);
    }
  }

  async function call(path, options = {}) {
    const state = saved();
    if (!state) throw new Error("Not paired to a Mac yet.");
    const { response, body } = await request(`${state.baseUrl}${path}`, {
      ...options,
      headers: {
        ...(options.body ? { "content-type": "application/json" } : {}),
        ...(state.token ? { authorization: `Bearer ${state.token}` } : {}),
      },
    }, "Cannot reach the Mac. Check that both devices are on the same network and the service is running.");
    if (!response.ok) {
      const error = new Error(body?.error || `Request failed (${response.status})`);
      // A 5xx may hide a saved record or a failed response write. Refusals
      // (4xx) are definite, so their key can be forgotten.
      error.uncertain = response.status >= 500;
      throw error;
    }
    const valid = path === "/v1/rooms" ? Array.isArray(body?.rooms)
      : path.startsWith("/v1/records?") ? Array.isArray(body?.records)
        : path === "/v1/send" && body?.record && typeof body.record === "object";
    if (!valid) {
      const error = new Error("The Mac returned an incomplete response.");
      error.uncertain = true;
      throw error;
    }
    return body;
  }

  // A send that fails after the request left the device may or may not have
  // landed. Remember one key per exact payload across reloads: the same
  // payload replays the original record, while changed text, room, or
  // recipients get a fresh key instead of a false idempotency conflict.
  // Unconfirmed keys are never silently evicted; a payload is forgotten only
  // when its send is confirmed or definitely refused. If storage refuses a
  // write, the in-memory map still covers this session.
  // randomUUID needs a secure context, which a webview's custom scheme may
  // not provide — getRandomValues always exists.
  const PENDING = "tearoom.pendingSends";
  // The outgoing payload is normalized once: recipient order is canonical
  // because the Store fingerprints mention order, and the author is trimmed
  // exactly as the CLI does. Identity and body therefore always agree.
  const payloadOf = ({ room, text, to, author }) => ({
    room,
    text,
    to: Array.isArray(to) ? [...to].sort() : [],
    author: String(author ?? "").trim(),
  });
  const identityOf = (payload) =>
    JSON.stringify([payload.room, payload.text, payload.to, payload.author]);
  const loadPending = () => {
    try {
      const value = JSON.parse(localStorage.getItem(PENDING) || "{}");
      return value && typeof value === "object" && !Array.isArray(value) ? value : {};
    } catch {
      return {};
    }
  };
  let pending = loadPending();
  const savePending = () => {
    try {
      localStorage.setItem(PENDING, JSON.stringify(pending));
    } catch {
      /* Storage may be refused; the in-memory map still covers this session. */
    }
  };
  const pendingKey = (identity) => {
    const saved = pending[identity];
    const savedKey = typeof saved === "string" ? saved : saved?.key;
    if (typeof savedKey === "string" && savedKey) {
      pending[identity] = savedKey;
      return savedKey;
    }
    const key = newKey();
    pending[identity] = key;
    savePending();
    return key;
  };
  const settlePending = (identity, key) => {
    const saved = pending[identity];
    const savedKey = typeof saved === "string" ? saved : saved?.key;
    if (savedKey !== key) return;
    delete pending[identity];
    savePending();
  };
  const resetPending = () => {
    pending = {};
    savePending();
  };

  return {
    kind: "remote",
    capabilities: { terminal: false, pick: false },
    connected: () => Boolean(saved()),
    savedAddress: () => saved()?.baseUrl || "",
    async pair(address, code) {
      // `collab pair` prints the address with its /v1 prefix; accept either
      // shape and store the bare origin — every call appends /v1 itself.
      const baseUrl = address
        .trim()
        .replace(/\/+$/, "")
        .replace(/\/v1$/, "");
      const { response, body } = await request(`${baseUrl}/v1/pair`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ code: code.trim() }),
      }, "Cannot reach that address. Check the network and the printed URL.");
      if (!response.ok) throw new Error(body?.error || `Pairing failed (${response.status})`);
      if (typeof body?.token !== "string" || typeof body?.workspace !== "string") {
        const error = new Error("The Mac returned an incomplete pairing response.");
        error.uncertain = true;
        throw error;
      }
      localStorage.setItem(
        REMOTE_KEY,
        JSON.stringify({ baseUrl, token: body.token, workspace: body.workspace }),
      );
      // Keys belong to the previous Mac; a new pairing starts clean.
      resetPending();
      return body;
    },
    disconnect() {
      localStorage.removeItem(REMOTE_KEY);
      resetPending();
    },
    async listWorkspaces() {
      const state = saved();
      const { rooms } = await call("/v1/rooms");
      return {
        actor: "",
        workspaces: [
          { root: state.workspace, name: state.workspace, rooms: rooms || [] },
        ],
      };
    },
    async records(_root, room, after) {
      return call(`/v1/records?room=${encodeURIComponent(room)}&after=${after}`);
    },
    async send({ room, text, to, author }) {
      const payload = payloadOf({ room, text, to, author });
      const identity = identityOf(payload);
      const key = pendingKey(identity);
      try {
        const result = await call("/v1/send", {
          method: "POST",
          body: JSON.stringify({ ...payload, key }),
        });
        settlePending(identity, key);
        // A saved record whose wake failed comes back as a warning; the
        // composer shows it exactly as the desktop face does.
        return { record: result.record, warning: result.warning ?? null };
      } catch (error) {
        // A definite refusal did not save; an uncertain failure keeps its
        // key so retrying the same payload can only replay that record.
        if (!error.uncertain) settlePending(identity, key);
        throw error;
      }
    },
  };
}

export const transport = isRemote() ? remote() : desktop();
