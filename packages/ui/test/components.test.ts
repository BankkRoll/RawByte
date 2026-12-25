import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { methodTone } from "../src/components/tag.tsx"

const FOLDER = join(import.meta.dirname, "../src/components")
/** The chat components, all written for Rawbyte. */
const AI_FOLDER = "ai"
const files = readdirSync(FOLDER).filter((file) => file !== AI_FOLDER)
const aiFiles = readdirSync(join(FOLDER, AI_FOLDER))
const sources = [...files, ...aiFiles.map((file) => join(AI_FOLDER, file))].map(
  (file) => ({
    file,
    text: readFileSync(join(FOLDER, file), "utf8"),
  })
)

/** Rawbyte's own components. The other 62 come from the shadcn preset. */
const OWN = [
  "action-button.tsx",
  "message-viewer.tsx",
  "tag.tsx",
  "theme-provider.tsx",
  "untrusted-text.tsx",
  "virtual-table.tsx",
]

describe("component files", () => {
  it("keeps the generated set without the browser's own select", () => {
    expect(files.filter((file) => !OWN.includes(file))).toHaveLength(62)
    // Left out on purpose. `select.tsx` is the only select, so do not add this one again.
    expect(files).not.toContain("native-select.tsx")
  })

  it("covers the chat components and gives them no select of their own", () => {
    expect(aiFiles.length).toBeGreaterThan(0)
    expect(aiFiles).not.toContain("native-select.tsx")
    for (const { file, text } of sources) {
      expect(text, file).not.toMatch(/<select[\s>]/)
    }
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
