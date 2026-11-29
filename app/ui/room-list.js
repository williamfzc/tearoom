// Room navigation for the shared app rail: workspace groups, Active/History
// task views, room trees, search, and the remembered selection across reopenings.
import { avatarFill, element, ageLabel } from "./ui.js";
const ROOM_SELECTION = "tearoom.selectedRoom";
export function rememberRoom(selection) {
  try {
    localStorage.setItem(ROOM_SELECTION, JSON.stringify(selection));
  } catch { /* Storage may be unavailable. */ }
}
export function restoreRoom(workspaces, onRestore) {
  let selection;
  try {
    selection = JSON.parse(localStorage.getItem(ROOM_SELECTION) || "null");
  } catch { return; }
  const workspace = selection && workspaces.find((w) => w.root === selection.root);
  const room = workspace?.rooms?.find((room) => room.id === selection.id);
  if (room) onRestore(selection.root, room);
}
function roomPreview(room) {
  const last = room.last;
  if (typeof last?.text !== "string" || !last.text) return room.parent ? "" : room.description || "";
  const author = typeof last.author === "string" ? last.author : "";
  return author ? `${author}: ${last.text}` : last.text;
}
function outcomePreview(room) {
  return roomPreview({ ...room, last: room.outcome ?? room.last });
}
const PROGRESS_GROUPS = [
  ["todo", "To do"],
  ["in_progress", "In progress"],
  ["delivered", "Delivered"],
  ["unknown", "Status unavailable"],
];
function projectLabel(workspace) {
  const name = workspace.name || workspace.root || "";
  const parts = name.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || name;
}
function roomButton(room, selected, historical = false) {
  const button = element("button", "room-item");
  button.type = "button";
  if (selected) button.setAttribute("aria-current", "true");
  button.title = room.description || room.name;
  const avatar = element("span", "avatar");
  avatar.setAttribute("aria-hidden", "true");
  avatarFill(avatar, room.name);
  const text = element("span", "row-text");
  const top = element("span", "row-top");
  top.append(element("span", "row-name", room.name));
  const at = (historical && room.outcome?.at) || room.last?.at;
  const time = at ? ageLabel(at) : "";
  if (time) top.append(element("time", "row-time", time));
  text.append(top, element("span", "row-preview", historical ? outcomePreview(room) : roomPreview(room)));
  button.append(avatar, text);
  return button;
}
function progressGroup(room) {
  return PROGRESS_GROUPS.some(([key]) => key === room.progress) ? room.progress : "unknown";
}
function roomKey(root, id) {
  return JSON.stringify([root, id]);
}
export class RoomList {
  constructor(container, search, onSelect, onAttention = null) {
    this.container = container;
    this.form = search;
    this.input = search.elements.namedItem("query");
    this.clear = search.elements.namedItem("clear");
    this.status = search.querySelector(".room-search-status");
    this.onSelect = onSelect;
    this.onAttention = onAttention;
    this.collapsed = new Set();
    this.workspaces = [];
    this.selected = null;
    this.taskView = "active";
    this.viewToggle = element("div", "task-view-toggle");
    this.viewToggle.setAttribute("role", "group");
    this.viewToggle.setAttribute("aria-label", "Task view");
    for (const [view, label] of [["active", "Active"], ["history", "History"]]) {
      const button = element("button", "task-view-tab", label); button.type = "button";
      button.dataset.taskView = view; button.setAttribute("aria-pressed", "false");
      button.addEventListener("click", () => this.setTaskView(view)); this.viewToggle.append(button);
    }
    search.before(this.viewToggle);
    search.addEventListener("input", () => this.updateSearch());
    search.addEventListener("submit", (event) => {
      event.preventDefault();
      if (this.input.value.trim()) this.container.querySelector(".room-item")?.click();
    });
    this.clear.addEventListener("click", () => this.clearSearch());
    search.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !event.isComposing && this.input.value) {
        event.preventDefault(); this.clearSearch();
      }
    });
  }
  updateSearch() { this.container.scrollTop = 0; this.render(this.workspaces, this.selected); }
  setTaskView(view) {
    if (!["active", "history"].includes(view) || this.taskView === view) return;
    this.taskView = view;
    this.container.scrollTop = 0;
    this.render(this.workspaces, this.selected);
  }
  setScope(taskFace, quiet = false) {
    const label = taskFace ? "Search tasks" : "Search rooms";
    if (this.input.placeholder !== label) {
      this.input.placeholder = label;
      this.input.setAttribute("aria-label", label);
    }
    this.form.hidden = quiet;
  }
  clearSearch() {
    this.input.value = "";
    this.updateSearch();
    this.input.focus();
  }
  button(key) {
    return this.container.querySelector(`[data-rail-key="${CSS.escape(key)}"]`);
  }
  focus(selection = this.selected) {
    const previous = selection && this.button(roomKey(selection.root, selection.id));
    (previous || this.container.querySelector(".room-item") || this.input).focus();
  }
  disclosure(button, key, group) {
    const expanded = !this.collapsed.has(key);
    group.id = `room-list-${encodeURIComponent(key)}`;
    group.hidden = !expanded;
    button.type = "button";
    button.dataset.railKey = key;
    button.setAttribute("aria-controls", group.id);
    button.setAttribute("aria-expanded", String(expanded));
    const arrow = element("span", "rail-chevron", "›");
    arrow.setAttribute("aria-hidden", "true");
    button.prepend(arrow);
    button.addEventListener("click", () => {
      if (expanded) this.collapsed.add(key);
      else this.collapsed.delete(key);
      this.render(this.workspaces, this.selected);
    });
    return expanded;
  }
  render(workspaces, selected) {
    // Polls rerun render every 2.5s; skip the DOM rebuild when nothing changed.
    const key = JSON.stringify([workspaces, selected, this.taskView, this.input.value, [...this.collapsed]]);
    if (key === this.renderKey) { this.workspaces = workspaces; this.selected = selected; return; }
    this.renderKey = key;
    this.workspaces = workspaces;
    this.selected = selected;
    const active = document.activeElement;
    const focusKey = this.container.contains(active) && active.dataset.railKey;
    const scrollTop = this.container.scrollTop;
    const query = this.input.value.trim().toLowerCase();
    const grouped = workspaces.some((workspace) => (workspace.rooms || []).some((room) => Object.hasOwn(room, "progress")));
    this.clear.hidden = !this.input.value;
    const sections = [];
    const legacy = [];
    const hasCatalog = workspaces.some(({ catalog }) => catalog);
    const taskWorkspace = workspaces.find(({ catalog }) => catalog);
    const hasTasks = Boolean(taskWorkspace?.rooms?.length);
    if (!hasTasks) this.taskView = "active";
    this.viewToggle.hidden = !hasTasks;
    for (const button of this.viewToggle.children) button.setAttribute("aria-pressed", String(button.dataset.taskView === this.taskView));
    this.setScope(hasCatalog, hasCatalog && !workspaces.some(({ rooms }) => rooms?.length));
    for (const workspace of workspaces) {
      if (this.taskView === "history" && hasCatalog && !workspace.catalog) continue;
      const rooms = workspace.rooms || [];
      const scoped = workspace.catalog ? this.roomsForView(rooms) : rooms;
      const matches = query ? scoped.filter((room) => this.matchesSearch(room, query)) : scoped;
      if (!matches.length && (query || workspace.catalog && this.taskView === "history")) continue;
      const destination = hasCatalog && !workspace.catalog ? legacy : sections;
      destination.push(this.workspaceSection(workspace, matches, Boolean(query), grouped));
    }
    if (legacy.length) {
      const projects = element("section", "legacy-projects");
      projects.setAttribute("aria-label", "Opened projects");
      projects.append(element("h2", "legacy-projects-title", "Projects"), ...legacy);
      sections.push(projects);
    }
    const status = !sections.length && hasCatalog ? (query
      ? (this.taskView === "history" ? "No past tasks match your search." : "No tasks match your search.")
      : this.taskView === "history" ? "No past tasks yet." : "No active tasks.") : query && !sections.length ? "No rooms match your search." : "";
    if (this.status.textContent !== status) this.status.textContent = status;
    this.container.replaceChildren(...sections);
    this.container.scrollTop = scrollTop;
    if (focusKey) (this.button(focusKey) || this.input).focus({ preventScroll: true });
  }
  roomsForView(rooms) {
    const history = this.taskView === "history";
    return rooms.filter((room) => (progressGroup(room) === "delivered") === history);
  }
  matchesSearch(room, query) {
    return [room.name, room.description, roomPreview(room), outcomePreview(room)].some((value) => typeof value === "string" && value.toLowerCase().includes(query));
  }
  workspaceSection(workspace, rooms, searching, grouped = false) {
    const { root } = workspace;
    if (workspace.catalog) {
      const section = element("section", "task-queue");
      section.setAttribute("aria-label", "Task list");
      this.progressSections(section, workspace, rooms, searching);
      return section;
    }
    const desktop = this.container.closest(".desktop-face");
    const name = desktop ? projectLabel(workspace) : (workspace.name || root);
    const section = element("section", "ws");
    section.setAttribute("aria-label", name);
    const collapsible = !searching && rooms.length > 0;
    const head = element(collapsible ? "button" : "h2", "ws-head");
    head.title = root;
    head.append(element("span", "ws-name", name));
    if (!desktop) head.append(element("span", "ws-count", String(rooms.length)));
    const roomGroup = element("div");
    section.append(head, roomGroup);
    if (collapsible && !this.disclosure(head, roomKey(root, null), roomGroup)) return section;
    if (grouped) this.progressSections(roomGroup, workspace, rooms, searching);
    else this.renderTree(roomGroup, root, rooms, searching);
    return section;
  }
  renderTree(container, root, rooms, searching, parentNames = null) {
    const ids = new Set(rooms.map(({ id }) => id));
    const byParent = new Map();
    for (const room of rooms) {
      const parent = !searching && ids.has(room.parent) ? room.parent : "";
      if (!byParent.has(parent)) byParent.set(parent, []);
      byParent.get(parent).push(room);
    }
    const historical = this.taskView === "history" && root === this.workspaces.find(({ catalog }) => catalog)?.root;
    const appendRooms = (target, parent, depth) => {
      for (const room of byParent.get(parent) || []) {
        const key = roomKey(root, room.id);
        const selected = this.selected?.root === root && this.selected.id === room.id;
        const item = roomButton(room, selected, historical);
        const seq = historical ? room.outcome?.seq : undefined;
        item.dataset.railKey = key;
        if (seq !== undefined) item.dataset.evidenceSeq = String(seq);
        item.addEventListener("click", () => this.onSelect(root, room, seq));
        const parentName = parentNames && room.parent && !ids.has(room.parent) && parentNames.get(room.parent);
        if (parentName) {
          const preview = item.querySelector(".row-preview");
          preview.classList.add("parent-context");
          preview.textContent = `↳ ${parentName}`;
        }
        const row = element("div", selected ? "room-row current" : "room-row"); row.style.paddingLeft = `${Math.min(depth, 4) * 12}px`;
        const alert = this.attentionButton(root, room, room.attentionRole, key);
        row.append(item); if (alert) row.append(alert);
        target.append(row);
        if (!searching && byParent.has(room.id)) {
          const children = element("div");
          const toggle = element("button", "room-toggle");
          toggle.setAttribute("aria-label", `Subrooms of ${room.name}`);
          row.prepend(toggle);
          target.append(children);
          if (this.disclosure(toggle, `${key}:subrooms`, children)) appendRooms(children, room.id, depth + 1);
        }
      }
    };
    appendRooms(container, "", 0);
  }
  attentionButton(root, room, role, key) {
    const missing = Boolean(room.directoryMissing);
    const unavailable = Boolean(room.directoryError) && !missing;
    if ((!role && !missing && !unavailable) || !this.onAttention) return null;
    const directory = missing ? "missing task directory" : "unavailable task directory";
    const button = element("button", "room-attention", "Needs you");
    button.type = "button";
    button.dataset.railKey = `${key}:attention`;
    button.title = role ? `Needs you — @${role}` : `Needs you — ${directory}`;
    button.setAttribute("aria-label", role ? `Needs you: open @${role}'s terminal in ${room.name}`
      : `Needs you: locate the ${directory} in ${room.name}`);
    button.addEventListener("click", (event) => {
      event.stopPropagation();
      this.onAttention(root, room, role || null);
    });
    return button;
  }
  progressSections(container, workspace, rooms, searching) {
    const historical = workspace.catalog && this.taskView === "history";
    const activityAt = (room) => (historical && room.outcome?.at) || room.last?.at || room.created || "";
    const recentFirst = (a, b) => activityAt(b).localeCompare(activityAt(a)) || a.name.localeCompare(b.name);
    if (historical) {
      const rows = element("div", "progress-rooms history-rooms");
      this.renderTree(rows, workspace.root, [...rooms].sort(recentFirst), true);
      container.append(rows);
      return;
    }
    const parentNames = new Map((workspace.rooms || []).map(({ id, name }) => [id, name]));
    const byProgress = new Map(PROGRESS_GROUPS.map(([key]) => [key, []]));
    rooms.forEach((room) => byProgress.get(progressGroup(room)).push(room));
    for (const [progress, label] of PROGRESS_GROUPS) {
      const groupRooms = byProgress.get(progress).sort(recentFirst);
      if (!groupRooms.length) continue;
      const group = element("section", "progress-group");
      group.setAttribute("aria-label", label);
      const heading = element("h3", "progress-head"); heading.textContent = label;
      group.append(heading);
      const rows = element("div", "progress-rooms"); group.append(rows);
      this.renderTree(rows, workspace.root, groupRooms, searching, parentNames);
      container.append(group);
    }
  }
}
