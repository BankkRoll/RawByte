import { describe, expect, it } from "vitest"

import { readLegalPage, readPage } from "../src/content/schema.ts"

const HEAD = {
  title: "The gate",
  description: "What the gate checks.",
  section: "Concepts",
  order: "1",
}

const page = (changes: Record<string, string | undefined> = {}) => {
  const head: Record<string, string | undefined> = { ...HEAD, ...changes }
  const lines = Object.entries(head).flatMap(([key, value]) =>
    value === undefined ? [] : `${key}: ${value}`
  )
  return `---\n${lines.join("\n")}\n---\n\nText\n`
}

describe("the head of a page", () => {
  it("is read together with the text", () => {
    expect(readPage(page())).toEqual({
      head: { ...HEAD, order: 1, group: null, nav: HEAD.title },
      body: "\nText\n",
    })
  })

  it("accepts quotes and Windows line ends", () => {
    const source = page({ title: '"A \\"quoted\\" title: here"' })
    expect(readPage(source.replaceAll("\n", "\r\n")).head.title).toBe(
      'A "quoted" title: here'
    )
  })

  it.each([
    ["a missing key", { title: undefined }, "add `title`"],
    ["an empty value", { title: "" }, "add `title`"],
    ["an unknown key", { draft: "true" }, "unknown key `draft`"],
    ["an unknown section", { section: "Blog" }, "unknown section"],
    ["an order that is no number", { order: "first" }, "must be a number"],
    ["a long description", { description: "x".repeat(160) }, "160 characters"],
  ])("refuses %s", (_name, changes, message) => {
    expect(() => readPage(page(changes))).toThrow(message)
  })

  it("has a group in Workbench and nowhere else", () => {
    const workbench = { section: "Workbench", group: "Record", nav: "Short" }
    expect(readPage(page(workbench)).head).toMatchObject(workbench)
    expect(() => readPage(page({ section: "Workbench" }))).toThrow("group")
    expect(() => readPage(page({ group: "Record" }))).toThrow("group")
    expect(() => readPage(page({ ...workbench, group: "Other" }))).toThrow(
      "group"
    )
  })

  it("refuses nesting, repeated keys and a missing head", () => {
    expect(() => readPage(page({ title: "a\n  b: c" }))).toThrow("cannot read")
    expect(() => readPage(page({ title: "a\ntitle: b" }))).toThrow("set twice")
    expect(() => readPage("Text")).toThrow("must start with a head")
  })
})

describe("the head of a legal page", () => {
  const legal = (effective: string) =>
    `---\ntitle: Terms\ndescription: The rules.\neffective: ${effective}\n---\nText`

  it("has a date", () => {
    expect(readLegalPage(legal("2026-12-25"))).toEqual({
      head: {
        title: "Terms",
        description: "The rules.",
        effective: "2026-12-25",
      },
      body: "Text",
    })
  })

  it.each(["2026-02-30", "soon", "2026"])("refuses the date %s", (date) => {
    expect(() => readLegalPage(legal(date))).toThrow("must be a date")
  })
})
