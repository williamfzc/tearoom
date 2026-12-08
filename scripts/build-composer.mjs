// Rebuild the offline TipTap vendor module from the locked scripts dependencies.
// The desktop CSP forbids runtime CDN imports, so app/ui imports this ESM file directly.
import { build } from "esbuild";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const entry = `
export { Editor } from "@tiptap/core";
export { default as Document } from "@tiptap/extension-document";
export { default as Paragraph } from "@tiptap/extension-paragraph";
export { default as Text } from "@tiptap/extension-text";
export { default as HardBreak } from "@tiptap/extension-hard-break";
export { default as History } from "@tiptap/extension-history";
export { default as Placeholder } from "@tiptap/extension-placeholder";
export { default as Mention } from "@tiptap/extension-mention";
`;

const result = await build({
  absWorkingDir: here,
  stdin: { contents: entry, resolveDir: here, sourcefile: "composer-vendor.js" },
  outfile: join(here, "../app/ui/vendor/composer.min.js"),
  bundle: true,
  format: "esm",
  minify: true,
  target: "es2020",
  legalComments: "inline",
  sourcemap: false,
  metafile: true,
});

const packages = new Map();
for (const input of Object.keys(result.metafile.inputs)) {
  let dir = dirname(join(here, input));
  while (dir.startsWith(here) && dir !== here) {
    try {
      const pkg = JSON.parse(await readFile(join(dir, "package.json"), "utf8"));
      packages.set(pkg.name, { dir, version: pkg.version, license: pkg.license });
      break;
    } catch { /* Not a package directory; walk toward scripts/. */ }
    dir = dirname(dir);
  }
}
let notices = "TipTap and ProseMirror licenses for composer.min.js\n";
for (const [name, meta] of [...packages].sort(([a], [b]) => a.localeCompare(b))) {
  const files = (await readdir(meta.dir)).filter((file) => /^(LICENSE|LICENCE|COPYING|NOTICE)/i.test(file));
  const text = files.length
    ? await Promise.all(files.map((file) => readFile(join(meta.dir, file), "utf8")))
    : [meta.license || "License text not supplied by package"];
  notices += `\n\n${name}@${meta.version}\n${text.join("\n")}`;
}
await writeFile(join(here, "../app/ui/vendor/composer.LICENSES.txt"), notices);
