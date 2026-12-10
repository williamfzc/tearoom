/**
 * Unit tests for the RichText Markdown subset.
 *
 * app/ui has no test runner, so this uses Node's built-in test runner plus
 * Vite's SSR module loader (both already installed) and needs no config:
 *   node --test src/components/RichText.test.mjs
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

let server;
let RichText;

before(async () => {
  server = await createServer({
    root: fileURLToPath(new URL("../..", import.meta.url)),
    server: { middlewareMode: true },
    appType: "custom",
    logLevel: "error",
    // Keep the dep optimizer from leaving .vite/deps_temp_* dirs per run.
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  ({ RichText } = await server.ssrLoadModule("/src/components/RichText.tsx"));
});

after(() => server.close());

const html = (text, props = {}) => renderToStaticMarkup(React.createElement(RichText, { text, ...props }));

test("continuous ordered items stay in one list", () => {
  assert.equal(html("1. one\n2. two\n3. three"),
    '<div><ol class="md-list"><li><span>one</span></li><li><span>two</span></li><li><span>three</span></li></ol></div>');
});

test("blank lines between ordered items keep one list", () => {
  assert.equal(html("1. one\n\n2. two"),
    '<div><ol class="md-list"><li><span>one</span></li><li><span>two</span></li></ol></div>');
  assert.equal(html("1. one\n\n\n2. two"),
    '<div><ol class="md-list"><li><span>one</span></li><li><span>two</span></li></ol></div>');
});

test("an ordered list keeps its non-1 start number", () => {
  assert.equal(html("3. three\n4. four"),
    '<div><ol class="md-list" start="3"><li><span>three</span></li><li><span>four</span></li></ol></div>');
});

test("later source numbers are cosmetic, not start attributes", () => {
  assert.equal(html("1. one\n2. two\n5. five"),
    '<div><ol class="md-list"><li><span>one</span></li><li><span>two</span></li><li><span>five</span></li></ol></div>');
});

test("a blank line does not restart a list that drops back to 1", () => {
  assert.equal(html("3. a\n\n1. b"),
    '<div><ol class="md-list" start="3"><li><span>a</span></li><li><span>b</span></li></ol></div>');
});

test("zero start numbers survive the start guard", () => {
  assert.equal(html("0. zero\n1. one"),
    '<div><ol class="md-list" start="0"><li><span>zero</span></li><li><span>one</span></li></ol></div>');
});

test("an indented unordered sub-item nests without resetting the ordered list", () => {
  assert.equal(html("1. one\n   - sub\n2. two"),
    '<div><ol class="md-list"><li><span>one</span><ul class="md-list"><li><span>sub</span></li></ul></li><li><span>two</span></li></ol></div>');
});

test("an indented ordered sub-item keeps its own numbering", () => {
  assert.equal(html("1. one\n   1. sub\n2. two"),
    '<div><ol class="md-list"><li><span>one</span><ol class="md-list"><li><span>sub</span></li></ol></li><li><span>two</span></li></ol></div>');
});

test("an ordered list interrupted by a paragraph resumes at its source number", () => {
  assert.equal(html("1. one\n\nnote\n\n2. two"),
    '<div><ol class="md-list"><li><span>one</span></li></ol><p><span>note</span></p><ol class="md-list" start="2"><li><span>two</span></li></ol></div>');
});

test("a heading between ordered items resumes at the source number", () => {
  assert.equal(html("1. one\n\n## head\n\n4. four"),
    '<div><ol class="md-list"><li><span>one</span></li></ol><h3 class="md-h"><span>head</span></h3><ol class="md-list" start="4"><li><span>four</span></li></ol></div>');
});

test("a nested ordered list keeps its own start number", () => {
  assert.equal(html("1. one\n\n   3. a\n   4. b\n2. two"),
    '<div><ol class="md-list"><li><span>one</span><ol class="md-list" start="3"><li><span>a</span></li><li><span>b</span></li></ol></li><li><span>two</span></li></ol></div>');
});

test("an ordered sub-list nests under an unordered parent", () => {
  assert.equal(html("- bullet\n  1. one\n  2. two\n- next"),
    '<div><ul class="md-list"><li><span>bullet</span><ol class="md-list"><li><span>one</span></li><li><span>two</span></li></ol></li><li><span>next</span></li></ul></div>');
});

test("any deeper indentation nests, including a single space", () => {
  // Deliberate simplification: indentation is a raw character count, not
  // CommonMark content-column arithmetic. Pinned so a future rewrite decides
  // explicitly before changing it.
  assert.equal(html("1. one\n 2. two"),
    '<div><ol class="md-list"><li><span>one</span><ol class="md-list" start="2"><li><span>two</span></li></ol></li></ol></div>');
});

test("a change of list type at the same indentation starts a new list", () => {
  assert.equal(html("1. one\n- bullet\n2. two"),
    '<div><ol class="md-list"><li><span>one</span></li></ol><ul class="md-list"><li><span>bullet</span></li></ul><ol class="md-list" start="2"><li><span>two</span></li></ol></div>');
});

test("a fenced code block is not parsed as a list", () => {
  assert.equal(html("```\n1. not a list\n```"),
    '<div><pre><code>1. not a list\n</code></pre></div>');
});

test("CRLF input parses as the same list", () => {
  assert.equal(html("1. one\r\n2. two\r\n"),
    '<div><ol class="md-list"><li><span>one</span></li><li><span>two</span></li></ol></div>');
  const tasks = html("- [x] done\r\n- [ ] todo\r\n");
  assert.match(tasks, /^<div><ul class="md-list"><li class="md-task-item"><span class="md-check checked" aria-hidden="true"><svg/);
  assert.match(tasks, /<span class="md-check" aria-hidden="true"><\/span><span>todo<\/span>/);
});

test("a fenced code block between ordered items resumes their source number", () => {
  assert.equal(html("1. one\n```\ncode\n```\n2. two"),
    '<div><ol class="md-list"><li><span>one</span></li></ol><pre><code>code\n</code></pre><ol class="md-list" start="2"><li><span>two</span></li></ol></div>');
});

test("task checkboxes still render inside lists", () => {
  const out = html("- [x] done\n- [ ] todo");
  assert.match(out, /^<div><ul class="md-list"><li class="md-task-item">/);
  assert.match(out, /<span class="md-check checked" aria-hidden="true"><svg/);
  assert.match(out, /<span class="md-check" aria-hidden="true"><\/span><span>todo<\/span>/);
});

test("task items keep nested sub-items in a block body", () => {
  assert.equal(html("- [ ] parent\n  - child"),
    '<div><ul class="md-list"><li class="md-task-item"><span class="md-check" aria-hidden="true"></span><div><span>parent</span><ul class="md-list"><li><span>child</span></li></ul></div></li></ul></div>');
  assert.match(html("1. step\n   - [ ] check\n2. next"),
    /<li><span>step<\/span><ul class="md-list"><li class="md-task-item"><span class="md-check" aria-hidden="true"><\/span><span>check<\/span><\/li><\/ul><\/li><li><span>next<\/span><\/li><\/ol>/);
});

test("links keep the http(s) whitelist", () => {
  assert.equal(html("[site](https://example.com)"),
    '<div><p><span><a href="https://example.com" target="_blank" rel="noopener noreferrer">site</a></span></p></div>');
  const unsafe = html("[bad](javascript:alert(1))");
  assert.doesNotMatch(unsafe, /<a /);
  assert.match(unsafe, /\[bad\]\(javascript:alert\(1\)/);
});

test("#N task links still resolve when tasks are provided", () => {
  const tasks = [{ id: "t1", number: 14, title: "Fix lists", status: "in_progress" }];
  const out = html("see #14", { tasks, onTask() {} });
  assert.match(out, /<button type="button" class="task-link" data-task-id="t1"/);
  assert.match(out, />#14<\/button>/);
});
