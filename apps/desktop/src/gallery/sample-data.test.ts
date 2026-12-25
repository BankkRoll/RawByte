import { readdirSync, readFileSync } from "node:fs"
import { expect, it } from "vitest"

const SOURCE = new URL("../", import.meta.url)

it("only the gallery and its entry can reach sample traffic", () => {
  const files = readdirSync(SOURCE, { recursive: true, encoding: "utf8" })
    .map((file) => file.replaceAll("\\", "/"))
    .filter(
      (file) => /(?<!\.test)\.tsx?$/.test(file) && !file.startsWith("gallery/")
    )
  const importers = files.filter((file) =>
    /["'][^"'\n]*(?:gallery\/|memory-source)[^"'\n]*["']/.test(
      readFileSync(new URL(file, SOURCE), "utf8")
    )
  )
  expect(files.length).toBeGreaterThan(50)
  expect(importers).toEqual(["main.tsx"])
})

it("the entry leaves the gallery out of the production build", () => {
  const entry = readFileSync(new URL("main.tsx", SOURCE), "utf8")
  const imports = entry.match(/import\(["']\.?[^)]*gallery[^)]*\)/g) ?? []
  const guards = entry.match(/import\.meta\.env\.MODE === "production"/g) ?? []
  expect(imports.length).toBeGreaterThan(0)
  expect(guards.length).toBeGreaterThanOrEqual(1)
  expect(entry).not.toMatch(/^import .*gallery/m)
})
