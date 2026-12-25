import type { Tokens } from "marked"
import { describe, expect, it } from "vitest"

import { loadPages, parsePage } from "../src/content/pages.ts"
import { plainMarkdown } from "../src/content/plain-markdown.ts"
import { rowsOf, stepsOf } from "../src/content/table-rows.ts"
import { SAMPLES } from "../src/data/samples.ts"
import { flatten } from "../src/markdown/parts.ts"
import { collapse, plainText } from "../src/markdown/plain-text.ts"

const parse = (body: string) =>
  parsePage(
    "start/page.md",
    `---\ntitle: Page\ndescription: About it.\nsection: Start\norder: 1\n---\n${body}`
  )

describe("a page as plain Markdown", () => {
  it("has full addresses and no parts of the site", () => {
    const text = plainMarkdown(
      parse(
        "::::steps\n## One\n\nPress [[Mod+K]], see [x](/docs/a/).\n\n:::result\nIt works.\n:::\n::::\n\n```text\n::: [[kept]]\n```"
      )
    )
    expect(text).toMatch(/^# Page\n\nAbout it\.\n\nSource: https:/)
    expect(text).toContain("**You should see:**\n\nIt works.")
    expect(text).toMatch(/\[x\]\(https:\/\/[^)]*\/docs\/a\/\)/)
    expect(text).toContain("::: [[kept]]")
    expect(text.replace(/```.*```/s, "")).not.toMatch(/:::|\[\[/)
  })
})

describe("extracts from a page", () => {
  const pages = [
    parse("::::steps\n## A\n\n## B\n::::\n\n| a | b |\n| - | - |\n| `x` | y |"),
  ]

  it("read rows and count steps", () => {
    expect(rowsOf(pages, "/docs/start/page/", ["x"])).toEqual([["x", "y"]])
    expect(stepsOf(pages, "/docs/start/page/")).toBe(2)
  })

  it("fail when something was renamed", () => {
    expect(() => rowsOf(pages, "/docs/start/page/", ["z"])).toThrow("no row z")
    expect(() => stepsOf(pages, "/docs/none/")).toThrow("no page")
    expect(() => stepsOf([parse("Text")], "/docs/start/page/")).toThrow(
      "no steps"
    )
  })
})

describe("the query fields", () => {
  it("are those of the source code", () => {
    const page = loadPages().find(
      ({ path }) => path === "/docs/reference/query-fields/"
    )
    const rows = flatten(page?.tokens ?? [])
      .filter((token): token is Tokens.Table => token.type === "table")
      .filter(({ header }) => header[0]?.text === "Field")
      .flatMap((table) => table.rows)
      .map((row) => row.map((cell) => collapse(plainText(cell.tokens))))
    const listed = rows.map(([name, description, , many, sort, areas]) => ({
      name,
      description: description?.replaceAll("`", ""),
      many,
      sort,
      areas,
    }))
    const byName = (
      a: { name: string | undefined },
      b: { name: string | undefined }
    ) => (a.name ?? "").localeCompare(b.name ?? "")
    expect(listed.sort(byName)).toEqual(
      SAMPLES.fields
        .map((field) => ({
          name: field.name,
          description: field.description,
          many: field.is_list ? "Yes" : "No",
          sort: field.is_sortable ? "Yes" : "No",
          areas: field.areas.length === 6 ? "All" : field.areas.join(", "),
        }))
        .sort(byName)
    )
  })
})
