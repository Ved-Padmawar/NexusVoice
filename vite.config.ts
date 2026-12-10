/// <reference types="vitest/config" />
import { defineConfig, withFilter } from "vite";
import { resolve } from "path";
import react from "@vitejs/plugin-react";
import svgr from "vite-plugin-svgr";
import tailwindcss from "@tailwindcss/vite";
import path from "path";
import { readFileSync } from "fs";

const pkg = JSON.parse(readFileSync("./package.json", "utf-8")) as { version: string };

// https://vite.dev/config/
export default defineConfig({
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
  },
  // svgr: provider marks import as components so they can be tinted.
  plugins: [
    react(),
    withFilter(svgr(), { load: { id: /\.svg\?react$/ } }),
    tailwindcss({ optimize: false }),
    // `REACT_SCAN=1 bun run tauri:dev` outlines every re-render. It must load
    // before React, so it goes first in each page's head.
    {
      name: "react-scan",
      apply: (_, { command }) => command === "serve" && process.env.REACT_SCAN === "1",
      transformIndexHtml: () => [
        { tag: "script", attrs: { type: "module", src: "/@id/react-scan/auto" }, injectTo: "head-prepend" },
      ],
    },
  ],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  // Cargo locks its build output mid-compile, which the watcher reports as EBUSY.
  server: {
    watch: { ignored: ["**/src-tauri/**", "**/.cargo-target/**"] },
  },
  build: {
    rollupOptions: {
      input: {
        main: resolve(import.meta.dirname, 'index.html'),
        pill: resolve(import.meta.dirname, 'pill.html'),
        meeting: resolve(import.meta.dirname, 'meeting.html'),
      },
    },
  },
  // Tests live under `src/__tests__/`, organized by domain, mirroring the backend
  // `src-tauri/tests/unit/`.
  test: {
    globals: true,
    environment: "jsdom",
    // One jsdom per worker, not per file; each file still gets its own VM context.
    pool: "vmThreads",
    // Reuse compiled modules across runs instead of re-transforming each time.
    fsModuleCache: true,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/__tests__/**/*.{test,spec}.{ts,tsx}"],
  },
});
