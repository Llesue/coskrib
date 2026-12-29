import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

const apiTarget = process.env.VITE_API_TARGET ?? "http://127.0.0.1:3000";
const rootDir = path.dirname(fileURLToPath(import.meta.url));
const version = fs.readFileSync(path.resolve(rootDir, "../VERSION"), "utf8").trim();

export default defineConfig({
  plugins: [tailwindcss(), svelte()],
  define: {
    __APP_VERSION__: JSON.stringify(version),
  },
  server: {
    port: 5173,
    proxy: {
      "/api": {
        target: apiTarget,
        changeOrigin: false,
        ws: true,
      },
    },
  },
  build: {
    target: "es2022",
    sourcemap: false,
    // The collaborative editor (ProseMirror + Yjs) plus headless UI lands
    // around 190 KB gzip; this is expected for the single app bundle.
    chunkSizeWarningLimit: 900,
  },
});
