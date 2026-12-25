import { describe, expect, it } from "vitest"

import type { SearchEntry } from "../src/content/pages.ts"
import { markWords, search } from "../src/scripts/search.ts"

const entry = (page: string, heading: string, text: string): SearchEntry => ({
  path: `/${page}/${heading}`,
  page,
  section: "Start",
  heading,
  text,
})

const ENTRIES = [
  entry("Traffic", "", "Requests pass the gate."),
  entry("Traffic", "Gate", "More."),
  entry("Gate", "", "Checks."),
  entry("Gate", "Limits", "Rate per host."),
]

const found = (query: string) =>
  search(ENTRIES, query).map(({ entry }) => entry.path)

describe("search", () => {
  it("puts titles before headings, and headings before text", () => {
    expect(found("gate")).toEqual(["/Gate/", "/Traffic/Gate", "/Traffic/"])
  })

  it("puts a title that starts with the word before a heading that equals it", () => {
    const entries = [
      entry("Callbacks", "Scope", "Text."),
      entry("Scope and the gate", "", "Text."),
    ]
    expect(search(entries, "scope")[0]?.entry.page).toBe("Scope and the gate")
  })

  it("needs every word, in any place and case", () => {
    expect(found("GATE rate")).toEqual(["/Gate/Limits"])
    expect(found("gate missing")).toEqual([])
    expect(found("  ")).toEqual([])
  })

  it("treats every character as text", () => {
    expect(found(".*")).toEqual([])
    expect(markWords("a.*b", [".*"])).toEqual([
      { text: "a", isMatch: false },
      { text: ".*", isMatch: true },
      { text: "b", isMatch: false },
    ])
  })

  it("shows the part of a long text that matched", () => {
    const text = `${"before ".repeat(50)}needle after`
    const [result] = search([entry("A", "", text)], "needle")
    expect(result?.excerpt).toMatch(/^\.\.\. .*needle after$/)
  })
})
