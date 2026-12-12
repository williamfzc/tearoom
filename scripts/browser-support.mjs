// Shared browser harness pieces for the checked-in UI probes.

import { createServer } from "node:http";
import { globSync } from "node:fs";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { homedir, platform } from "node:os";
import { dirname, extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const TAURI_CONF = resolve(dirname(fileURLToPath(import.meta.url)), "..", "app", "tauri.conf.json");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".png": "image/png",
};

export async function loadChromium(label = "browser") {
  const candidates = [process.env.PLAYWRIGHT, "playwright"];
  candidates.push(...globSync(`${homedir()}/.npm/_npx/*/node_modules/playwright/index.mjs`).sort().reverse());
  for (const candidate of candidates.filter(Boolean)) {
    try {
      return (await import(candidate)).chromium;
    } catch {
      // Try the next supported installation.
    }
  }
  console.error(`${label}: Playwright not found. Set PLAYWRIGHT=/path/to/playwright/index.mjs or install it.`);
  process.exit(2);
}

function cachedChrome() {
  const suffixes = platform() === "darwin"
    ? ["chromium-*/chrome-mac*/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"]
    : ["chromium-*/chrome-linux/chrome", "chromium-*/chrome-linux64/chrome"];
  const caches = platform() === "darwin"
    ? [`${homedir()}/Library/Caches/ms-playwright`]
    : [`${homedir()}/.cache/ms-playwright`, `${homedir()}/.cache/ms-playwright-go`];
  for (const cache of caches) {
    for (const suffix of suffixes) {
      const hits = globSync(`${cache}/${suffix}`).sort().reverse();
      if (hits.length) return hits[0];
    }
  }
  return undefined;
}

export function browserOptions(chromium) {
  if (process.env.CHROME) return { executablePath: process.env.CHROME };
  const bundled = chromium.executablePath?.();
  if (bundled && existsSync(bundled)) return { executablePath: bundled };
  const cached = cachedChrome();
  return cached ? { executablePath: cached } : {};
}

export async function startUiServer(uiRoot) {
  const UI = resolve(uiRoot);
  let tauriCsp = "";
  try {
    const conf = JSON.parse(await readFile(TAURI_CONF, "utf8"));
    if (typeof conf?.app?.security?.csp === "string") tauriCsp = conf.app.security.csp;
  } catch {
    // Allow running against an exported bundle without app/tauri.conf.json nearby.
  }
  const server = createServer(async (req, res) => {
    let path;
    try {
      path = normalize(decodeURIComponent(new URL(req.url, "http://127.0.0.1").pathname));
    } catch {
      res.writeHead(400).end("bad request");
      return;
    }
    if (path === "/") path = "/index.html";
    const file = resolve(join(UI, path));
    if (file !== UI && !file.startsWith(`${UI}/`)) {
      res.writeHead(403).end("forbidden");
      return;
    }
    try {
      const body = await readFile(file);
      const headers = { "content-type": MIME[extname(file)] || "application/octet-stream" };
      if (extname(file) === ".html" && tauriCsp) headers["content-security-policy"] = tauriCsp;
      res.writeHead(200, headers);
      res.end(body);
    } catch {
      res.writeHead(404).end("not found");
    }
  });
  await new Promise((done, fail) => {
    server.once("error", fail);
    server.listen(0, "127.0.0.1", done);
  });
  return { server, baseUrl: `http://127.0.0.1:${server.address().port}` };
}
