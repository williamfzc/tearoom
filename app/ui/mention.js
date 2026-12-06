// Bot mention syntax, autocomplete, and keyboard handling for composers.

import { element } from "./ui.js";

const mentionStart = String.raw`(?:^|[\s\p{Script=Han}\p{P}\p{S}])[@＠]`;
const botName = String.raw`[\p{L}\p{Nd}][\p{L}\p{Nd}_-]*`;
const mentionAtCaret = new RegExp(`${mentionStart}(${botName}|)$`, "u");
const fullMention = new RegExp(`${mentionStart}(${botName})`, "gu");

export function mentionedNames(text) {
  return new Set(Array.from(text.matchAll(fullMention), (match) => match[1]));
}

export function initMentionInput({ input, list, candidates, onChoose }) {
  let mention = null;
  let options = [];
  let active = 0;
  let dismissed = null;
  let composing = false;
  let openedFromButton = false;

  const close = () => {
    mention = null;
    openedFromButton = false;
    options = [];
    list.hidden = true;
    list.replaceChildren();
    input.removeAttribute("aria-activedescendant");
  };
  const highlight = () => {
    for (const [index, option] of [...list.children].entries()) {
      option.setAttribute("aria-selected", String(index === active));
    }
    const current = list.children[active];
    if (!current) return;
    input.setAttribute("aria-activedescendant", current.id);
    current.scrollIntoView({ block: "nearest" });
  };
  const choose = (name) => {
    if (!mention) return;
    const { start, end } = mention;
    // Strip the query first: the surface's reaction to onChoose must see the
    // text the user actually meant to keep.
    input.setRangeText("", start, end, "end");
    onChoose(name);
    close();
  };
  const update = () => {
    const caret = input.selectionStart;
    const match = input.value.slice(0, caret).match(mentionAtCaret);
    if (composing || document.activeElement !== input || (!openedFromButton && (!match || caret !== input.selectionEnd))) {
      close();
      return;
    }
    const query = openedFromButton ? "" : match[1];
    const start = openedFromButton ? caret : caret - query.length - 1;
    const key = openedFromButton ? "button" : `${start}:${query}`;
    const prefix = query.toLowerCase();
    const found = candidates().filter((candidate) =>
      candidate.name.toLowerCase().startsWith(prefix),
    );
    if (key === dismissed || !found.length) {
      close();
      return;
    }
    const same = found.length === options.length &&
      found.every(({ name, note }, index) => name === options[index].name && note === options[index].note);
    if (key === mention?.key && same) return;
    mention = { start, end: caret, key };
    options = found;
    active = 0;
    list.replaceChildren(...found.map((candidate, index) => {
      const option = document.createElement("li");
      option.id = `${list.id}-${index}`;
      option.className = "mention-option"; option.setAttribute("role", "option");
      option.append(element("span", "", `@${candidate.name}`));
      if (candidate.note) option.append(element("small", "mention-purpose", candidate.note));
      option.addEventListener("pointerdown", (event) => event.preventDefault());
      option.addEventListener("click", () => choose(candidate.name));
      return option;
    }));
    list.hidden = false;
    highlight();
  };
  input.addEventListener("compositionstart", () => { composing = true; close(); });
  input.addEventListener("compositionend", () => { composing = false; update(); });
  input.addEventListener("blur", () => close());
  input.addEventListener("click", () => { openedFromButton = false; update(); });
  input.addEventListener("selectionchange", update);
  input.addEventListener("input", () => { openedFromButton = false; dismissed = null; update(); });
  return {
    update,
    close,
    open() {
      if (openedFromButton && mention) {
        close();
        return;
      }
      input.focus();
      openedFromButton = true;
      dismissed = null;
      update();
    },
    // Consumes the keys the suggestion list owns; returns true when handled,
    // so the surface's own Enter/Escape behavior steps aside.
    keydown(event) {
      if (event.isComposing || event.keyCode === 229) return true;
      if (["ArrowUp", "ArrowDown", "Escape", "Enter", "Tab"].includes(event.key)) update();
      if (!mention) return false;
      switch (event.key) {
        case "ArrowUp":
        case "ArrowDown": {
          event.preventDefault();
          active = (active + (event.key === "ArrowUp" ? -1 : 1) + options.length) % options.length;
          highlight();
          return true;
        }
        case "Escape": {
          event.preventDefault();
          dismissed = mention.key;
          close();
          return true;
        }
        case "Tab":
        case "Enter": {
          if (event.shiftKey) return false;
          event.preventDefault();
          choose(options[active].name);
          return true;
        }
      }
      return false;
    },
  };
}
