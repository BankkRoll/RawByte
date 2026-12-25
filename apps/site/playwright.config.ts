import { defineConfig } from "@playwright/test"

import { BASE_PATH } from "./site.config.ts"

const ORIGIN = "http://127.0.0.1:4174"

export default defineConfig({
  testDir: "e2e",
  outputDir: "node_modules/.cache/playwright",
  workers: 4,
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  reporter: "list",
  timeout: 600_000,
  use: {
    actionTimeout: 10_000,
    baseURL: ORIGIN + BASE_PATH,
    // Uses the browser of the system, so nothing is downloaded.
    channel: process.env.RAWBYTE_BROWSER ?? "chrome",
    contextOptions: { reducedMotion: "reduce" },
  },
  webServer: {
    command: "pnpm build && pnpm preview",
    url: ORIGIN + BASE_PATH,
    reuseExistingServer: false,
    timeout: 120_000,
  },
})
