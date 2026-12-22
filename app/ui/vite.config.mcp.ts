// Single-file Vite build for the embedded Tearoom MCP Apps (SEP-1865) UI bundle.
// Outputs a self-contained app/dist-mcp/index.html without xterm or bundled webfonts.
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";

function singleFileBundle(): Plugin {
  return {
    name: "tearoom-mcp-singlefile",
    apply: "build",
    enforce: "post",
    generateBundle(_, bundle) {
      const htmlKey = Object.keys(bundle).find((key) => key.endsWith(".html"));
      if (!htmlKey) throw new Error("MCP build produced no HTML output");
      const htmlAsset = bundle[htmlKey];
      if (htmlAsset.type !== "asset" || typeof htmlAsset.source !== "string") {
        throw new Error("Unexpected MCP HTML asset format");
      }

      let html = htmlAsset.source;
      const inlinedKeys: string[] = [];

      for (const [key, item] of Object.entries(bundle)) {
        if (item.type === "asset" && key.endsWith(".css")) {
          const css = typeof item.source === "string" ? item.source : new TextDecoder().decode(item.source);
          const escapedKey = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          const linkRe = new RegExp(`<link[^>]+href=["'](?:\\./)?${escapedKey}["'][^>]*>`, "i");
          if (linkRe.test(html)) {
            const safeCss = css.replace(/<\/style/gi, "<\\/style");
            html = html.replace(linkRe, () => `<style>${safeCss}</style>`);
            inlinedKeys.push(key);
          }
        }
      }

      for (const [key, item] of Object.entries(bundle)) {
        if (item.type === "chunk" && item.isEntry) {
          const escapedKey = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          const scriptRe = new RegExp(`<script[^>]+src=["'](?:\\./)?${escapedKey}["'][^>]*></script>`, "i");
          if (scriptRe.test(html)) {
            const safeCode = item.code.replace(/<\/script/gi, "<\\/script");
            html = html.replace(scriptRe, () => `<script type="module">${safeCode}</script>`);
            inlinedKeys.push(key);
          }
        }
      }

      for (const key of inlinedKeys) {
        delete bundle[key];
      }
      delete bundle[htmlKey];
      this.emitFile({
        type: "asset",
        fileName: "index.html",
        source: html,
      });
    },
  };
}

export default defineConfig({
  base: "./",
  plugins: [react(), singleFileBundle()],
  build: {
    outDir: "../dist-mcp",
    emptyOutDir: true,
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
    modulePreload: false,
    rollupOptions: {
      input: resolve(import.meta.dirname, "mcp.html"),
      output: {
        codeSplitting: false,
      },
    },
  },
});
