import { defineConfig } from "@playwright/test"

const BROWSER_SUITE_URL = "http://127.0.0.1:4173"

const SPEED = /speed\.spec\.ts$/

export default defineConfig({
  testDir: "e2e",
  outputDir: "node_modules/.cache/playwright",
  workers: process.env.CI ? 4 : 1,
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  reporter: "list",
  timeout: 180_000,
  use: {
    actionTimeout: 10_000,
    baseURL: BROWSER_SUITE_URL,
    // Uses the browser of the system, so nothing is downloaded.
    channel: process.env.RAWBYTE_BROWSER ?? "chrome",
    // The end state is what counts, and animations would make it depend on timing.
    contextOptions: { reducedMotion: "reduce" },
  },
  projects: [
    { name: "screens", testIgnore: SPEED },
    // Measures frame times, so nothing else may run at the same time.
    { name: "speed", testMatch: SPEED, workers: 1, dependencies: ["screens"] },
  ],
  webServer: {
    command: "pnpm build:browser && pnpm preview:browser",
    url: BROWSER_SUITE_URL,
    reuseExistingServer: false,
    timeout: 120_000,
  },
})
