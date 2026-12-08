// Vite owns the static desktop bundle and local HMR server for the Tauri Outside UI.
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { readFileSync } from "node:fs";

const fontLicense = {
  name: "font-license",
  generateBundle() {
    this.emitFile({
      type: "asset",
      fileName: "Google-Sans-Flex-LICENSE.txt",
      source: readFileSync(new URL("./node_modules/@fontsource-variable/google-sans-flex/LICENSE", import.meta.url)),
    });
  },
};

export default defineConfig({
  base: "./",
  plugins: [react(), fontLicense],
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    license: { fileName: "THIRD-PARTY-LICENSES.md" },
  },
});
