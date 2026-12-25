import { readFileSync } from "node:fs"
import { join } from "node:path"
import { defineConfig } from "vitest/config"

import { pages } from "./build/pages.ts"
import { tokens } from "./build/tokens.ts"
import { BASE_PATH } from "./site.config.ts"

const root = import.meta.dirname
const APP_STYLES = join(root, "../../packages/ui/src/styles/globals.css")

export default defineConfig({
  root,
  base: BASE_PATH,
  plugins: [tokens(() => readFileSync(APP_STYLES, "utf8")), pages(root)],
  server: { host: "127.0.0.1", port: 5174, strictPort: true },
  preview: { host: "127.0.0.1", port: 4174, strictPort: true },
  build: {
    target: ["chrome111", "safari16.4", "firefox128"],
    // The content policy allows no `data:` address.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
  },
  test: {
    include: ["test/**/*.test.{ts,tsx}"],
    // Pages read colors from a stylesheet, which Vitest empties by default.
    css: true,
  },
})
