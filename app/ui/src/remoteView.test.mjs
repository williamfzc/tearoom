/**
 * Regression checks for mobile remote structured Ask rendering & submission.
 * Run with: node --test app/ui/src/remoteView.test.mjs
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  createView,
  formatMultiAskAnswer,
  normalizeAskOptions,
  normalizeAskQuestions,
} from "../../remote/view.js";

function withMockDom(fn) {
  const listeners = new Map();
  const prevDocument = globalThis.document;
  globalThis.document = {
    activeElement: null,
    addEventListener(type, handler) {
      const list = listeners.get(type) || [];
      list.push(handler);
      listeners.set(type, list);
    },
    querySelector() {
      return null;
    },
  };
  try {
    return fn((type, event) => {
      for (const handler of listeners.get(type) || []) handler(event);
    });
  } finally {
    globalThis.document = prevDocument;
  }
}

test("normalizeAskOptions accepts both strings and structured option objects", () => {
  const opts = normalizeAskOptions([
    "Legacy",
    { label: "Canary", description: "10% traffic first", recommended: true },
    { label: "" },
    42,
  ]);
  assert.deepEqual(opts, [
    { label: "Legacy", description: "", recommended: false },
    { label: "Canary", description: "10% traffic first", recommended: true },
  ]);
});

test("createView renders structured Ask option labels without [object Object]", () => {
  withMockDom((dispatch) => {
    const root = { innerHTML: "" };
    const answers = [];
    const state = {
      mode: "app",
      screen: "task",
      selectedId: "t-1",
      drafts: {},
      detail: {
        id: "t-1",
        title: "Rollout",
        status: "waiting",
        records: [],
        asks: [
          {
            seq: 7,
            author: "bot-1",
            text: "How should we ship?",
            options: [
              { label: "Canary", description: "10% first", recommended: true },
              { label: "Full", description: "100% immediately" },
            ],
          },
        ],
      },
    };
    const render = createView(root, state, {
      answer: (...args) => answers.push(args),
      back: () => {},
      loadProject: () => Promise.resolve(),
      loadTask: () => Promise.resolve(),
      logout: () => {},
      refresh: () => {},
      saveStatus: () => {},
      setNotice: () => {},
      submitRecord: () => {},
    });
    render();
    assert.equal(root.innerHTML.includes("[object Object]"), false);
    assert.match(root.innerHTML, /data-option="Canary"/);
    assert.match(root.innerHTML, /Recommended/);
    assert.match(root.innerHTML, /10% first/);

    const target = {
      dataset: { action: "answer", kind: "task", seq: "7", option: "Canary" },
      closest: () => target,
    };
    dispatch("click", { target });
    assert.deepEqual(answers, [["task", "t-1", "7", "Canary", target]]);
  });
});

test("createView renders and submits multi-question structured Asks", () => {
  withMockDom((dispatch) => {
    const root = { innerHTML: "" };
    const answers = [];
    const state = {
      mode: "app",
      screen: "project",
      selectedId: "p-1",
      drafts: {},
      detail: {
        id: "p-1",
        title: "Direct",
        bots: [],
        records: [],
        asks: [
          {
            seq: 12,
            author: "bot-1",
            text: "Two quick checks",
            options: [],
            questions: [
              { question: "Environment?", options: [{ label: "Staging", recommended: true }, { label: "Prod" }] },
              { question: "Rollout window?", options: [] },
            ],
          },
        ],
      },
    };
    const render = createView(root, state, {
      answer: (...args) => answers.push(args),
      back: () => {},
      loadProject: () => Promise.resolve(),
      loadTask: () => Promise.resolve(),
      logout: () => {},
      refresh: () => {},
      saveStatus: () => {},
      setNotice: () => {},
      submitRecord: () => {},
    });
    render();
    assert.equal(root.innerHTML.includes("[object Object]"), false);
    assert.match(root.innerHTML, /1\. Environment\?/);
    assert.match(root.innerHTML, /2\. Rollout window\?/);
    assert.match(root.innerHTML, /data-form="answer-multi"/);

    // Pick option for question 0 and fill text draft for question 1.
    const pickTarget = {
      dataset: { action: "pick-option", draftKey: "answer:project:12:0", option: "Staging" },
      closest: () => pickTarget,
    };
    dispatch("click", { target: pickTarget });
    state.drafts["answer:project:12:1"] = "Tonight 22:00";

    const submitBtn = {};
    const form = {
      dataset: { form: "answer-multi", kind: "project", seq: "12" },
      closest: () => form,
      querySelector: () => submitBtn,
    };
    dispatch("submit", { preventDefault: () => {}, target: form });
    assert.deepEqual(answers, [
      ["project", "p-1", "12", "1. Environment?: Staging\n2. Rollout window?: Tonight 22:00", submitBtn],
    ]);
  });
});

test("formatMultiAskAnswer requires every question to have a non-empty answer", () => {
  const qs = normalizeAskQuestions({
    text: "",
    questions: [{ question: "A?" }, { question: "B?" }],
  });
  assert.equal(formatMultiAskAnswer(qs, (i) => (i === 0 ? "yes" : "")), "");
  assert.equal(formatMultiAskAnswer(qs, (i) => (i === 0 ? "yes" : "no")), "1. A?: yes\n2. B?: no");
});
