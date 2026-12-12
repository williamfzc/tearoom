// Renders the mobile workspace and preserves the phone's editable drafts.

const STATUS_LABELS = {
  todo: "To do",
  in_progress: "In progress",
  waiting: "Waiting",
  delivered: "Delivered",
  canceled: "Canceled",
};

export function editableFocused() {
  const active = document.activeElement;
  return Boolean(active && active.matches("textarea, input, select"));
}

export function normalizeAskOptions(raw) {
  if (!Array.isArray(raw)) return [];
  const out = [];
  for (const item of raw) {
    if (typeof item === "string" && item.trim()) {
      out.push({ label: item.trim(), description: "", recommended: false });
    } else if (item && typeof item === "object" && typeof item.label === "string" && item.label.trim()) {
      out.push({
        label: item.label.trim(),
        description: typeof item.description === "string" ? item.description.trim() : "",
        recommended: item.recommended === true,
      });
    }
  }
  return out;
}

export function normalizeAskQuestions(ask) {
  if (Array.isArray(ask?.questions) && ask.questions.length) {
    const valid = ask.questions
      .filter((q) => q && typeof q.question === "string" && q.question.trim())
      .map((q) => ({ question: q.question.trim(), options: normalizeAskOptions(q.options) }));
    if (valid.length) return valid;
  }
  return [{ question: String(ask?.text || ""), options: normalizeAskOptions(ask?.options) }];
}

export function formatMultiAskAnswer(questions, getAnswer) {
  const parts = [];
  for (let i = 0; i < questions.length; i++) {
    const value = String(getAnswer(i) || "").trim();
    if (!value) return "";
    parts.push(`${i + 1}. ${questions[i].question}: ${value}`);
  }
  return parts.join("\n");
}

export function createView(root, state, actions) {
  const { answer, back, loadProject, loadTask, logout, refresh, saveStatus, setNotice, submitRecord } = actions;

  function escapeHtml(value) {
    return String(value == null ? "" : value).replace(/[&<>"']/g, (character) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[character]));
  }

  function display(value, fallback) {
    return value == null || value === "" ? (fallback || "") : String(value);
  }

  function statusMarkup(value) {
    const key = String(value || "todo");
    return `<span class="status ${escapeHtml(key)}">${escapeHtml(STATUS_LABELS[key] || key)}</span>`;
  }

  function noticeMarkup() {
    if (!state.notice) return "";
    const className = state.notice.success ? "notice success" : "notice";
    return `<div class="${className}" role="status">${escapeHtml(state.notice.message)}</div>`;
  }

  function editingSnapshot() {
    const active = document.activeElement;
    if (!active || !active.matches("textarea, input, select")) return null;
    const marker = active.dataset.draftKey || active.dataset.preserve;
    if (!marker) return null;
    return {
      marker,
      start: active.selectionStart,
      end: active.selectionEnd,
    };
  }

  function restoreEditing(snapshot) {
    if (!snapshot) return;
    const escapedMarker = CSS.escape(snapshot.marker);
    const target = document.querySelector(
      `[data-draft-key="${escapedMarker}"], [data-preserve="${escapedMarker}"]`,
    );
    if (!target) return;
    target.focus({ preventScroll: true });
    if (typeof target.setSelectionRange === "function") {
      target.setSelectionRange(snapshot.start, snapshot.end);
    }
  }

  function render() {
    const snapshot = editingSnapshot();
    if (state.mode === "loading") root.innerHTML = loadingMarkup();
    else if (state.mode === "connect") root.innerHTML = connectMarkup();
    else root.innerHTML = appMarkup();
    restoreEditing(snapshot);
  }

  function spinnerMarkup() {
    return `<svg class="spinner-svg" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="9" opacity="0.22"/><path d="M12 3a9 9 0 0 1 8.46 5.92"/></svg>`;
  }

  function loadingMarkup() {
    return `<section class="state-screen">${spinnerMarkup()}<p>Opening Tearoom…</p></section>`;
  }

  function brandMarkMarkup() {
    return `<div class="brand-mark" aria-hidden="true"><svg viewBox="170 160 684 684" width="22" height="22" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="M472 240 Q482 316 548 326 Q482 336 472 412 Q462 336 396 326 Q462 316 472 240 Z" stroke-width="42"/><path d="M300 470 H644 Q660 470 660 486 C660 634 584 726 472 726 C448 726 424 722 402 714 L346 756 Q334 764 338 750 L350 688 C308 646 284 574 284 486 Q284 470 300 470 Z" stroke-width="52"/><path d="M656 520 C714 514 744 542 740 584 C736 626 692 652 624 646" stroke-width="52"/></svg></div>`;
  }

  function connectMarkup() {
    return `<section class="state-screen">${brandMarkMarkup()}<h1>Connect to Tearoom</h1><p class="state-copy">Open the invitation from your desktop on this phone to read projects and talk with your Bots.</p>${noticeMarkup()}</section>`;
  }

  function appMarkup() {
    const title = state.screen === "home"
      ? "Workspace"
      : state.detail ? display(state.detail.title, "Details") : "Tearoom";
    let body = "";
    if (state.screen === "home") body = homeMarkup();
    else if (state.screen === "project") body = projectMarkup();
    else body = taskMarkup();
    const refreshIcon = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/></svg>`;
    return `<div class="app-shell"><header class="topbar"><div class="brand">${brandMarkMarkup()}<div class="brand-copy"><span class="brand-name">Tearoom</span><span class="brand-context">${escapeHtml(title)}</span></div></div><div class="top-actions"><button class="icon-button" type="button" data-action="refresh" aria-label="Refresh">${refreshIcon}</button><button class="text-button" type="button" data-action="logout">Log out</button></div></header><div class="content">${noticeMarkup()}${body}</div></div>`;
  }

  function homeMarkup() {
    const workspace = state.workspace || { projects: [], bots: [] };
    const projects = workspace.projects || [];
    const bots = workspace.bots || [];
    return `<div class="page-heading"><div><h1>Workspace</h1><p>Projects, Tasks, and Bots</p></div></div><section class="section"><div class="section-title"><h2>Projects</h2></div><div class="list">${projects.length ? projects.map(projectCard).join("") : `<div class="empty"><p>No projects yet.</p></div>`}</div></section><section class="section"><div class="section-title"><h2>Bots</h2></div><div class="list">${bots.length ? bots.map(botCard).join("") : `<div class="empty"><p>No Bots connected.</p></div>`}</div></section>`;
  }

  function projectCard(project) {
    const tasks = project.tasks || [];
    const taskMarkup = tasks.length
      ? `<div class="task-list">${tasks.map(taskRow).join("")}</div>`
      : "";
    return `<article class="list-card"><button class="project-open" type="button" data-action="open-project" data-id="${escapeHtml(project.id)}"><span class="card-line"><span class="card-title">${escapeHtml(display(project.title, "Untitled project"))}</span><span class="card-meta">${tasks.length} task${tasks.length === 1 ? "" : "s"}</span></span></button>${taskMarkup}</article>`;
  }

  function taskRow(task) {
    return `<button class="task-row" type="button" data-action="open-task" data-id="${escapeHtml(task.id)}"><span class="task-number">#${escapeHtml(display(task.number, ""))}</span><span class="task-row-title">${escapeHtml(display(task.title, "Untitled task"))}</span>${statusMarkup(task.status)}</button>`;
  }

  function botCard(bot) {
    return `<button class="list-card" type="button" data-action="open-project" data-id="${escapeHtml(bot.directProjectId || "")}"><span class="card-line"><span class="card-title">${escapeHtml(display(bot.name, "Unnamed Bot"))}</span><span class="card-meta">Direct chat</span></span><span class="card-subtitle">Open conversation</span></button>`;
  }

  function detailBack() {
    return `<button class="back-button" type="button" data-action="back"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m15 6-6 6 6 6"/></svg>Workspace</button>`;
  }

  function projectMarkup() {
    const project = state.detail || { title: "Project", bots: [], records: [], asks: [] };
    const bots = (project.bots || []).map((bot) => `<span class="bot-pill">${escapeHtml(display(bot.name, "Bot"))}</span>`).join("");
    return `${detailBack()}<div class="detail-heading"><h1>${escapeHtml(display(project.title, "Untitled project"))}</h1><div class="detail-meta">${bots || "<span>No Bots listed</span>"}</div></div>${recordsMarkup(project.records)}${decisionsMarkup(project.asks, "project")}${composerMarkup("project", project.id)}`;
  }

  function taskMarkup() {
    const task = state.detail || { title: "Task", status: "todo", records: [], asks: [] };
    const selectedStatus = state.drafts[`statusSet:${task.id}`] || task.status;
    const options = Object.keys(STATUS_LABELS).map((key) => `<option value="${key}"${key === selectedStatus ? " selected" : ""}>${escapeHtml(STATUS_LABELS[key])}</option>`).join("");
    return `${detailBack()}<div class="detail-heading"><h1>${escapeHtml(display(task.title, "Untitled task"))}</h1><div class="detail-meta">${statusMarkup(task.status)}${task.number != null ? `<span>#${escapeHtml(task.number)}</span>` : ""}</div></div><div class="status-row"><select class="status-select" data-action="status-select" data-preserve="task-status" aria-label="Task status">${options}</select><button type="button" class="secondary-button" data-action="save-status">Save</button></div><input class="reason-input" data-preserve="status-reason" placeholder="Reason for this change (optional)" value="${escapeHtml(state.drafts.statusReason || "")}" />${task.description ? `<p class="description">${escapeHtml(task.description)}</p>` : ""}${recordsMarkup(task.records)}${decisionsMarkup(task.asks, "task")}${composerMarkup("task", task.id)}`;
  }

  function recordsMarkup(records) {
    const visibleRecords = (records || []).filter((record) => record.text != null && String(record.text).trim());
    if (!visibleRecords.length) return `<div class="empty"><p>No activity yet.</p></div>`;
    const items = visibleRecords.map((record) => {
      const isAsk = record.askOptions && record.askOptions.length;
      const className = isAsk ? "record is-ask" : "record";
      const reply = record.replyTo != null ? `<div class="reply-ref">Reply to e${escapeHtml(record.replyTo)}</div>` : "";
      return `<article class="${className}"><div class="record-head"><span class="record-author">${escapeHtml(display(record.author, "Tearoom"))}</span><span class="record-seq">e${escapeHtml(display(record.seq, "?"))}</span></div><p class="record-text">${escapeHtml(record.text)}</p>${reply}</article>`;
    }).join("");
    return `<section class="section records" aria-label="Activity">${items}</section>`;
  }

  function optionInnerMarkup(option) {
    const badge = option.recommended ? ` <span class="choice-badge">Recommended</span>` : "";
    const desc = option.description ? `<span class="choice-desc">${escapeHtml(option.description)}</span>` : "";
    return `<span class="choice-label">${escapeHtml(option.label)}${badge}</span>${desc}`;
  }

  function decisionsMarkup(asks, kind) {
    if (!asks || !asks.length) return "";
    const items = asks.map((ask) => {
      const questions = normalizeAskQuestions(ask);
      if (questions.length > 1) {
        const blocks = questions.map((q, idx) => {
          const qKey = `answer:${kind}:${ask.seq}:${idx}`;
          const selected = state.drafts[qKey] || "";
          const control = q.options.length
            ? `<div class="choice-list">${q.options.map((opt) => `<button class="choice-button${selected === opt.label ? " is-selected" : ""}${opt.recommended ? " is-recommended" : ""}" type="button" data-action="pick-option" data-draft-key="${escapeHtml(qKey)}" data-option="${escapeHtml(opt.label)}" aria-pressed="${selected === opt.label ? "true" : "false"}">${optionInnerMarkup(opt)}</button>`).join("")}</div>`
            : `<input data-draft-key="${escapeHtml(qKey)}" value="${escapeHtml(selected)}" placeholder="Write an answer…" aria-label="${escapeHtml(q.question)}" />`;
          return `<div class="decision-question"><p class="decision-text">${idx + 1}. ${escapeHtml(q.question)}</p>${control}</div>`;
        }).join("");
        const intro = ask.text ? `<p class="decision-text">${escapeHtml(ask.text)}</p>` : "";
        return `<article class="decision"><p class="decision-label">Decision · e${escapeHtml(ask.seq)}</p>${intro}<form class="decision-form multi-decision" data-form="answer-multi" data-kind="${escapeHtml(kind)}" data-seq="${escapeHtml(ask.seq)}">${blocks}<button class="secondary-button" type="submit">Submit answers</button></form></article>`;
      }
      const single = questions[0];
      const choices = single.options.map((option) => `<button class="choice-button${option.recommended ? " is-recommended" : ""}" type="button" data-action="answer" data-kind="${escapeHtml(kind)}" data-seq="${escapeHtml(ask.seq)}" data-option="${escapeHtml(option.label)}">${optionInnerMarkup(option)}</button>`).join("");
      const answerKey = `answer:${kind}:${ask.seq}`;
      const textAnswer = `<form class="decision-form" data-form="answer" data-kind="${escapeHtml(kind)}" data-seq="${escapeHtml(ask.seq)}"><input data-answer-text data-draft-key="${escapeHtml(answerKey)}" value="${escapeHtml(state.drafts[answerKey] || "")}" placeholder="Write an answer…" aria-label="Answer decision" /><button class="secondary-button" type="submit">Answer</button></form>`;
      return `<article class="decision"><p class="decision-label">Decision · e${escapeHtml(ask.seq)}</p><p class="decision-text">${escapeHtml(single.question)}</p><div class="choice-list">${choices || textAnswer}</div></article>`;
    }).join("");
    return `<section class="decisions" aria-label="Decisions"><div class="section-title"><h2>Needs your answer</h2><span>${asks.length}</span></div>${items}</section>`;
  }

  function composerMarkup(kind, id) {
    const key = `${kind}:${id}`;
    const label = kind === "project" ? "Project message" : "Task note";
    const placeholder = kind === "project" ? "Write a message…" : "Add a note…";
    const button = kind === "project" ? "Send" : "Save note";
    return `<form class="composer" data-form="${kind}" data-id="${escapeHtml(id)}"><textarea data-draft-key="${escapeHtml(key)}" placeholder="${placeholder}" aria-label="${label}">${escapeHtml(state.drafts[key] || "")}</textarea><div class="composer-actions"><span class="composer-hint">${kind === "project" ? "Send to this conversation" : "Visible in the task timeline"}</span><button class="primary-button" type="submit">${button}</button></div></form>`;
  }

  document.addEventListener("input", (event) => {
    const target = event.target;
    if (target.dataset && target.dataset.draftKey) state.drafts[target.dataset.draftKey] = target.value;
    if (target.dataset && target.dataset.preserve === "status-reason") state.drafts.statusReason = target.value;
  });

  document.addEventListener("change", (event) => {
    const target = event.target;
    if (target.dataset && target.dataset.preserve === "task-status") {
      state.drafts[`statusSet:${state.selectedId}`] = target.value;
    }
  });

  document.addEventListener("click", (event) => {
    const target = event.target.closest("[data-action]");
    if (!target) return;
    const action = target.dataset.action;
    if (action === "logout") {
      logout();
    } else if (action === "refresh") {
      refresh();
    } else if (action === "back") {
      back();
    } else if (action === "open-project" && target.dataset.id) {
      loadProject(target.dataset.id).catch((error) => {
        setNotice(error.message);
        render();
      });
    } else if (action === "open-task" && target.dataset.id) {
      loadTask(target.dataset.id).catch((error) => {
        setNotice(error.message);
        render();
      });
    } else if (action === "answer") {
      answer(target.dataset.kind, state.selectedId, target.dataset.seq, target.dataset.option, target);
    } else if (action === "pick-option" && target.dataset.draftKey) {
      state.drafts[target.dataset.draftKey] = target.dataset.option || "";
      render();
    } else if (action === "save-status") {
      saveStatus(state.selectedId);
    }
  });

  document.addEventListener("submit", (event) => {
    event.preventDefault();
    const form = event.target.closest("form[data-form]");
    if (!form) return;
    if (form.dataset.form === "answer") {
      const input = form.querySelector("[data-answer-text]");
      const value = input.value.trim();
      if (value) answer(form.dataset.kind, state.selectedId, form.dataset.seq, value, form.querySelector("button"));
    } else if (form.dataset.form === "answer-multi") {
      const ask = (state.detail?.asks || []).find((a) => String(a.seq) === form.dataset.seq);
      const formatted = ask ? formatMultiAskAnswer(normalizeAskQuestions(ask), (i) => state.drafts[`answer:${form.dataset.kind}:${form.dataset.seq}:${i}`]) : "";
      if (formatted) answer(form.dataset.kind, state.selectedId, form.dataset.seq, formatted, form.querySelector("button[type='submit']"));
    } else {
      submitRecord(form.dataset.form, form.dataset.id, form);
    }
  });

  return render;
}
