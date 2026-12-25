import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { methodTone } from "../src/components/tag.tsx"

const FOLDER = join(import.meta.dirname, "../src/components")
const files = readdirSync(FOLDER)
const sources = files.map((file) => ({
  file,
  text: readFileSync(join(FOLDER, file), "utf8"),
}))

/** Rawbyte's own components. The other 62 come from the shadcn preset. */
const OWN = ["action-button.tsx", "tag.tsx", "theme-provider.tsx"]

describe("component files", () => {
  it("keeps the generated set without the browser's own select", () => {
    expect(files.filter((file) => !OWN.includes(file))).toHaveLength(62)
    // Left out on purpose. `select.tsx` is the only select, so do not add this one again.
    expect(files).not.toContain("native-select.tsx")
  })

  it("imports nothing from an app and no second theme system", () => {
    for (const { file, text } of sources) {
      expect(text, file).not.toMatch(/from "(?:@\/|@rawbyte\/desktop|next-)/)
    }
  })

  it("draws focus outlines at full strength", () => {
    for (const { file, text } of sources) {
      expect(text, file).not.toMatch(/ring-(?:sidebar-)?(?:ring|destructive)\//)
    }
  })

  it("stores nothing in the browser", () => {
    for (const { file, text } of sources) {
      expect(text, file).not.toMatch(
        /document\.cookie|localStorage|sessionStorage/
      )
    }
  })
})

describe("methodTone", () => {
  it("treats methods as case-sensitive and unknown ones as other", () => {
    expect(methodTone("GET")).toBe("method-read")
    expect(methodTone("PATCH")).toBe("method-write")
    expect(methodTone("DELETE")).toBe("method-delete")
    expect(methodTone("get")).toBe("method-other")
    expect(methodTone("PROPFIND")).toBe("method-other")
    expect(methodTone("constructor")).toBe("method-other")
  })
})
