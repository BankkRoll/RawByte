import { resolve } from "node:path"
import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { configDefaults, defineConfig } from "vitest/config"

import { offlineAssets } from "./build/offline-assets.ts"
import tauri from "./src-tauri/tauri.conf.json" with { type: "json" }

const policy = Object.entries(tauri.app.security.csp)
  .map(([directive, sources]) => `${directive} ${sources}`)
  .join("; ")

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss(), offlineAssets()],
  resolve: { alias: { "@": resolve(import.meta.dirname, "src") } },
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  preview: {
    host: "127.0.0.1",
    port: 4173,
    strictPort: true,
    // The browser suite runs under the policy of the real app.
    headers: { "Content-Security-Policy": policy },
  },
  test: { exclude: [...configDefaults.exclude, "e2e/**"] },
  build: {
    outDir: mode === "browser" ? "dist-browser" : "dist",
    // Tailwind CSS 4 needs these engines, which are newer than Tauri's own defaults.
    target: ["chrome111", "safari16.4"],
    // The content policy allows fonts from files only, never from data URLs.
    assetsInlineLimit: 0,
    reportCompressedSize: false,
  },
}))
