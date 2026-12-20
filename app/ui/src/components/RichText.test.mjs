/**
 * Unit tests for the RichText Markdown & GFM renderer.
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
const compact = (markup) => markup.replace(/\n+(?=<(?:ul|ol|p|li|\/blockquote)\b)/g, "").replace(/>\s+</g, "><");

test("continuous ordered items stay in one list", () => {
  assert.equal(compact(html("1. one\n2. two\n3. three")),
    '<div><ol class="md-list"><li>one</li><li>two</li><li>three</li></ol></div>');
});

test("blank lines between ordered items keep one list", () => {
  assert.equal(compact(html("1. one\n\n2. two")),
    '<div><ol class="md-list"><li><p>one</p></li><li><p>two</p></li></ol></div>');
  assert.equal(compact(html("1. one\n\n\n2. two")),
    '<div><ol class="md-list"><li><p>one</p></li><li><p>two</p></li></ol></div>');
});

test("an ordered list keeps its non-1 start number", () => {
  assert.equal(compact(html("3. three\n4. four")),
    '<div><ol class="md-list" start="3"><li>three</li><li>four</li></ol></div>');
});

test("later source numbers are cosmetic, not start attributes", () => {
  assert.equal(compact(html("1. one\n2. two\n5. five")),
    '<div><ol class="md-list"><li>one</li><li>two</li><li>five</li></ol></div>');
});

test("a blank line does not restart a list that drops back to 1", () => {
  assert.equal(compact(html("3. a\n\n1. b")),
    '<div><ol class="md-list" start="3"><li><p>a</p></li><li><p>b</p></li></ol></div>');
});

test("zero start numbers survive the start guard", () => {
  assert.equal(compact(html("0. zero\n1. one")),
    '<div><ol class="md-list" start="0"><li>zero</li><li>one</li></ol></div>');
});

test("an indented unordered sub-item nests without resetting the ordered list", () => {
  assert.equal(compact(html("1. one\n   - sub\n2. two")),
    '<div><ol class="md-list"><li>one<ul class="md-list"><li>sub</li></ul></li><li>two</li></ol></div>');
});

test("an indented ordered sub-item keeps its own numbering", () => {
  assert.equal(compact(html("1. one\n   1. sub\n2. two")),
    '<div><ol class="md-list"><li>one<ol class="md-list"><li>sub</li></ol></li><li>two</li></ol></div>');
});

test("an ordered list interrupted by a paragraph resumes at its source number", () => {
  assert.equal(compact(html("1. one\n\nnote\n\n2. two")),
    '<div><ol class="md-list"><li>one</li></ol><p>note</p><ol class="md-list" start="2"><li>two</li></ol></div>');
});

test("a heading between ordered items resumes at the source number", () => {
  assert.equal(compact(html("1. one\n\n## head\n\n4. four")),
    '<div><ol class="md-list"><li>one</li></ol><h2 class="md-h">head</h2><ol class="md-list" start="4"><li>four</li></ol></div>');
});

test("a nested ordered list keeps its own start number", () => {
  assert.equal(compact(html("1. one\n\n   3. a\n   4. b\n2. two")),
    '<div><ol class="md-list"><li><p>one</p><ol class="md-list" start="3"><li>a</li><li>b</li></ol></li><li><p>two</p></li></ol></div>');
});

test("an ordered sub-list nests under an unordered parent", () => {
  assert.equal(compact(html("- bullet\n  1. one\n  2. two\n- next")),
    '<div><ul class="md-list"><li>bullet<ol class="md-list"><li>one</li><li>two</li></ol></li><li>next</li></ul></div>');
});

test("single-space indentation follows CommonMark and stays in the same list", () => {
  assert.equal(compact(html("1. one\n 2. two")),
    '<div><ol class="md-list"><li>one</li><li>two</li></ol></div>');
});

test("a change of list type at the same indentation starts a new list", () => {
  assert.equal(compact(html("1. one\n- bullet\n2. two")),
    '<div><ol class="md-list"><li>one</li></ol><ul class="md-list"><li>bullet</li></ul><ol class="md-list" start="2"><li>two</li></ol></div>');
});

test("a fenced code block is not parsed as a list", () => {
  assert.equal(html("```\n1. not a list\n```"),
    '<div><pre><code>1. not a list\n</code></pre></div>');
});

test("CRLF input parses as the same list", () => {
  assert.equal(compact(html("1. one\r\n2. two\r\n")),
    '<div><ol class="md-list"><li>one</li><li>two</li></ol></div>');
  const tasks = compact(html("- [x] done\r\n- [ ] todo\r\n"));
  assert.match(tasks, /^<div><ul class="md-list"><li class="md-task-item"><span class="md-check checked" aria-hidden="true"><svg/);
  assert.match(tasks, /<span class="md-check" aria-hidden="true"><\/span>todo<\/li><\/ul><\/div>$/);
});

test("a fenced code block between ordered items resumes their source number", () => {
  assert.equal(compact(html("1. one\n```\ncode\n```\n2. two")),
    '<div><ol class="md-list"><li>one</li></ol><pre><code>code\n</code></pre><ol class="md-list" start="2"><li>two</li></ol></div>');
});

test("task checkboxes still render inside lists", () => {
  const out = compact(html("- [x] done\n- [ ] todo"));
  assert.match(out, /^<div><ul class="md-list"><li class="md-task-item">/);
  assert.match(out, /<span class="md-check checked" aria-hidden="true"><svg/);
  assert.match(out, /<span class="md-check" aria-hidden="true"><\/span>todo<\/li><\/ul><\/div>$/);
});

test("task items keep nested sub-items in a block body", () => {
  assert.equal(compact(html("- [ ] parent\n  - child")),
    '<div><ul class="md-list"><li class="md-task-item"><span class="md-check" aria-hidden="true"></span><div>parent<ul class="md-list"><li>child</li></ul></div></li></ul></div>');
  assert.match(compact(html("1. step\n   - [ ] check\n2. next")),
    /<li>step<ul class="md-list"><li class="md-task-item"><span class="md-check" aria-hidden="true"><\/span>check<\/li><\/ul><\/li><li>next<\/li><\/ol>/);
});

test("GFM tables render with scroll wrapper and headers", () => {
  const out = compact(html("| Col A | Col B |\n| --- | --- |\n| 1 | 2 |"));
  assert.equal(out,
    '<div><div class="md-table-wrap"><table class="md-table"><thead><tr><th>Col A</th><th>Col B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table></div></div>');
});

test("blockquotes, horizontal rules, strikethrough, and h1-h6 render natively", () => {
  const out = compact(html("> quoted\n\n---\n\n~~gone~~\n\n# H1\n## H2\n### H3\n#### H4\n##### H5\n###### H6"));
  assert.match(out, /<blockquote class="md-blockquote"><p>quoted<\/p><\/blockquote>/);
  assert.match(out, /<hr class="md-hr"\/>/);
  assert.match(out, /<del class="md-del">gone<\/del>/);
  for (let level = 1; level <= 6; level++) {
    assert.match(out, new RegExp(`<h${level} class="md-h">H${level}</h${level}>`));
  }
});

test("GFM autolinks render as safe external anchors", () => {
  assert.equal(html("visit https://example.com"),
    '<div><p>visit <a href="https://example.com" target="_blank" rel="noopener noreferrer">https://example.com</a></p></div>');
});

test("links keep the http(s) whitelist and strip disallowed URLs", () => {
  assert.equal(html("[site](https://example.com)"),
    '<div><p><a href="https://example.com" target="_blank" rel="noopener noreferrer">site</a></p></div>');
  assert.equal(html("[http](http://example.com)"),
    '<div><p><a href="http://example.com" target="_blank" rel="noopener noreferrer">http</a></p></div>');
  for (const url of ["javascript:alert(1)", "data:text/html,<script>alert(1)</script>", "mailto:a@b.com", "/relative"]) {
    const unsafe = html(`[bad](${url})`);
    assert.doesNotMatch(unsafe, /<a\b/);
    assert.match(unsafe, /bad/);
  }
});

test("raw HTML tags are escaped, never injected", () => {
  const out = html("<script>alert(1)</script>");
  assert.doesNotMatch(out, /<script\b/i);
  assert.match(out, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
});

test("#N task links resolve in text, tables, blockquotes, and respect guards", () => {
  const tasks = [{ id: "t1", number: 14, title: "Fix lists", status: "in_progress" }];
  const props = { tasks, onTask() {} };

  const out = html("see #14", props);
  assert.match(out, /<button type="button" class="task-link" data-task-id="t1"/);
  assert.match(out, />#14<\/button>/);

  assert.match(html("查看#14", props), /data-task-id="t1"/);
  assert.match(compact(html("> note #14", props)), /<blockquote class="md-blockquote">.*data-task-id="t1"/);
  assert.match(html("| item | #14 |\n| --- | --- |\n| ref | #14 |", props), /<td><button[^>]+data-task-id="t1"/);
  assert.match(html("**#14**", props), /<strong><button[^>]+data-task-id="t1"/);

  for (const skipped of ["PR #14", "**PR** #14", "*commit* #14", "commit #14", "step #14", "line #14", "foo#14"]) {
    assert.doesNotMatch(html(skipped, props), /data-task-id="t1"/);
  }
  assert.doesNotMatch(html("`#14`", props), /<button\b/);
  assert.doesNotMatch(html("```\n#14\n```", props), /<button\b/);
  assert.doesNotMatch(html("[ref #14](https://example.com)", props), /<button\b/);
});
