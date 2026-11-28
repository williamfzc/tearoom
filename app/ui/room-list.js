// Room navigation for the shared app rail: workspace groups, room trees,
// search, and the remembered selection across reopenings.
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
function roomButton(room, selected) {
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
  const time = room.last ? ageLabel(room.last.at) : "";
  if (time) top.append(element("time", "row-time", time));
  text.append(top, element("span", "row-preview", roomPreview(room)));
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
    search.addEventListener("input", () => this.updateSearch());
    search.addEventListener("submit", (event) => {
      event.preventDefault();
      if (this.input.value.trim()) this.container.querySelector(".room-item")?.click();
    });
    this.clear.addEventListener("click", () => this.clearSearch());
    search.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !event.isComposing && this.input.value) {
        event.preventDefault();
        this.clearSearch();
      }
    });
  }
  updateSearch() {
    this.container.scrollTop = 0;
    this.render(this.workspaces, this.selected);
  }
  // The search names the list it filters — tasks in the task workspace,
  // rooms in opened projects — and steps aside on a first run.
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
    this.workspaces = workspaces;
    this.selected = selected;
    const active = document.activeElement;
    const focusKey = this.container.contains(active) && active.dataset.railKey;
    const scrollTop = this.container.scrollTop;
    const query = this.input.value.trim().toLowerCase();
    const grouped = workspaces.some((workspace) =>
      (workspace.rooms || []).some((room) => Object.hasOwn(room, "progress")),
    );
    this.clear.hidden = !this.input.value;
    const sections = [];
    const legacy = [];
    const hasCatalog = workspaces.some(({ catalog }) => catalog);
    // Tasks when the task workspace is listed; aside while it is still empty.
    this.setScope(hasCatalog, hasCatalog && !workspaces.some(({ rooms }) => rooms?.length));
    for (const workspace of workspaces) {
      const rooms = workspace.rooms || [];
      const matches = query ? rooms.filter((room) => room.name.toLowerCase().includes(query)) : rooms;
      if (query && !matches.length) continue;
      const destination = hasCatalog && !workspace.catalog ? legacy : sections;
      destination.push(this.workspaceSection(workspace, matches, Boolean(query), grouped));
    }
    if (legacy.length) {
      const projects = element("section", "legacy-projects");
      projects.setAttribute("aria-label", "Opened projects");
      projects.append(element("h2", "legacy-projects-title", "Projects"), ...legacy);
      sections.push(projects);
    }
    const status = query && !sections.length
      ? (hasCatalog ? "No tasks match your search." : "No rooms match your search.") : "";
    if (this.status.textContent !== status) this.status.textContent = status;
    this.container.replaceChildren(...sections);
    this.container.scrollTop = scrollTop;
    if (focusKey) (this.button(focusKey) || this.input).focus({ preventScroll: true });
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
    const appendRooms = (target, parent, depth) => {
      for (const room of byParent.get(parent) || []) {
        const key = roomKey(root, room.id);
        const selected = this.selected?.root === root && this.selected.id === room.id;
        const item = roomButton(room, selected);
        item.dataset.railKey = key;
        item.addEventListener("click", () => this.onSelect(root, room));
        const parentName = parentNames && room.parent && !ids.has(room.parent) && parentNames.get(room.parent);
        if (parentName) {
          const preview = item.querySelector(".row-preview");
          preview.classList.add("parent-context");
          preview.textContent = `↳ ${parentName}`;
        }
        // The row carries the selection so the highlight encloses the
        // Needs-you marker sharing the grid with the room's button.
        const row = element("div", selected ? "room-row current" : "room-row");
        row.style.paddingLeft = `${Math.min(depth, 4) * 12}px`;
        row.append(item);
        const alert = this.attentionButton(root, room, room.attentionRole, key);
        if (alert) row.append(alert);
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

  // One marker for every reason a Room needs the person. A Bot keeps the
  // marker's action; a missing directory only joins its title.
  attentionButton(root, room, role, key) {
    const missing = Boolean(room.directoryMissing);
    if ((!role && !missing) || !this.onAttention) return null;
    const button = element("button", "room-attention", "Needs you");
    button.type = "button";
    button.dataset.railKey = `${key}:attention`;
    button.title = role ? `Needs you — @${role}${missing ? ", and the task directory is missing" : ""}`
      : "Needs you — the task directory is missing";
    button.setAttribute("aria-label", role ? `Needs you: open @${role}'s terminal in ${room.name}`
      : `Needs you: locate the missing task directory in ${room.name}`);
    button.addEventListener("click", (event) => {
      event.stopPropagation();
      this.onAttention(root, room, role || null);
    });
    return button;
  }
  progressSections(container, workspace, rooms, searching) {
    const parentNames = new Map((workspace.rooms || []).map(({ id, name }) => [id, name]));
    const activityAt = (room) => room.last?.at || room.created || "";
    const byProgress = new Map(PROGRESS_GROUPS.map(([key]) => [key, []]));
    rooms.forEach((room) => byProgress.get(progressGroup(room)).push(room));
    for (const [progress, label] of PROGRESS_GROUPS) {
      const groupRooms = byProgress.get(progress)
        .sort((a, b) => activityAt(b).localeCompare(activityAt(a)) || a.name.localeCompare(b.name));
      if (!groupRooms.length) continue;
      const group = element("section", "progress-group");
      group.setAttribute("aria-label", label);
      const heading = element("h3", "progress-head");
      heading.textContent = label;
      group.append(heading);
      const rows = element("div", "progress-rooms");
      group.append(rows);
      this.renderTree(rows, workspace.root, groupRooms, searching, parentNames);
      container.append(group);
    }
  }
}
