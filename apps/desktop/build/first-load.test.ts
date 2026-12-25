/** Keeps what the window loads first small, and keeps development screens out of the app. */
import { resolve } from "node:path"
import { build, type Rolldown } from "vite"
import { beforeAll, expect, it, vi } from "vitest"

/**
 * Most characters of code that run before the first screen appears.
 *
 * The window shows nothing until this code has run, and a slow computer needs about a tenth of a
 * second for each 300,000 characters. React, the icons and the frame need almost all of it. When a
 * change goes above the limit, load the new code with the screen that uses it.
 */
const BUDGET = 820_000

let chunks: Rolldown.OutputChunk[] = []

beforeAll(async () => {
  // Vitest sets it to "test", which would bring the development build of React.
  vi.stubEnv("NODE_ENV", "production")
  const built = await build({
    root: resolve(import.meta.dirname, ".."),
    mode: "production",
    logLevel: "error",
    build: { write: false },
  })
  vi.unstubAllEnvs()
  const outputs = Array.isArray(built) ? built : [built]
  chunks = outputs
    .flatMap((part) => ("output" in part ? part.output : []))
    .filter((file) => file.type === "chunk")
}, 120_000)

/** Follows static imports only. The others are loaded on demand. */
function firstLoad(): Rolldown.OutputChunk[] {
  const found = new Set(chunks.filter(({ isEntry }) => isEntry))
  for (const { imports } of found) {
    for (const chunk of chunks) {
      if (imports.includes(chunk.fileName)) found.add(chunk)
    }
  }
  return [...found]
}

const modulesOf = (files: readonly Rolldown.OutputChunk[]) =>
  files.flatMap(({ moduleIds }) =>
    moduleIds.map((id) => id.replaceAll("\\", "/"))
  )

it("loads little before the first screen", () => {
  const first = firstLoad()
  expect(first.length).toBeGreaterThan(0)
  const size = first.reduce((sum, { code }) => sum + code.length, 0)
  expect(size).toBeLessThan(BUDGET)
})

it("loads each large screen on demand", () => {
  const all = modulesOf(chunks)
  const first = new Set(modulesOf(firstLoad()))
  for (const screen of [
    "/src/agent/agent-view.tsx",
    "/src/decoder/decoder-screen.tsx",
    "/src/settings/settings-view.tsx",
    "/src/traffic/traffic-screen.tsx",
    "/src/welcome/welcome.tsx",
  ]) {
    const id = all.find((one) => one.endsWith(screen))
    expect(id, screen).toBeDefined()
    expect(first.has(id ?? ""), screen).toBe(false)
  }
})

it("holds no development screen and no made-up data", () => {
  expect(
    modulesOf(chunks).filter((id) => id.includes("/src/gallery/"))
  ).toEqual([])
})
