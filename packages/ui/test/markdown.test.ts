import { describe, expect, it } from "vitest"

import {
  type Block,
  type Inline,
  linkAddress,
  MarkdownReader,
  readInline,
  readMarkdown,
} from "../src/lib/markdown.ts"

const text = (value: string): Inline => ({ kind: "text", text: value })

const inside = (nodes: readonly Inline[]): string =>
  nodes
    .map((node) => {
      if (node.kind === "text" || node.kind === "code") return node.text
      if (node.kind === "break") return "\n"
      if (node.kind === "citation") return `[^${node.mark}]`
      return inside(node.children)
    })
    .join("")

/** Whether a link or anything else that acts is somewhere in the result. */
const addresses = (value: unknown): string[] => {
  if (Array.isArray(value)) return value.flatMap(addresses)
  if (typeof value !== "object" || value === null) return []
  const own =
    "address" in value && typeof value.address === "string"
      ? [value.address]
      : []
  return [...own, ...Object.values(value).flatMap(addresses)]
}

function random(seed: number) {
  let state = seed
  return (limit: number) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0
    return (state >>> 8) % limit
  }
}

describe("readMarkdown", () => {
  it("reads headings, paragraphs and rules", () => {
    expect(readMarkdown("## Title ##\none\ntwo\n\n---\nthree")).toEqual([
      { kind: "heading", level: 2, children: [text("Title")] },
      { kind: "paragraph", children: [text("one two")] },
      { kind: "rule" },
      { kind: "paragraph", children: [text("three")] },
    ])
  })

  it("keeps code exactly, also with a shorter fence inside", () => {
    expect(readMarkdown("````HTTP\nGET / \n```\n\n  x\n````\nafter")).toEqual([
      {
        kind: "code",
        language: "http",
        text: "GET / \n```\n\n  x",
        isOpen: false,
      },
      { kind: "paragraph", children: [text("after")] },
    ])
  })

  it("nests lists, code in lists and check boxes", () => {
    const [list] = readMarkdown(
      "1. one\n   - [x] inner\n   - [ ] other\n\n   more\n2. two\n   ```\n   code\n   ```"
    )
    expect(list).toMatchObject({
      kind: "list",
      start: 1,
      items: [
        {
          blocks: [
            { kind: "paragraph" },
            {
              kind: "list",
              items: [{ isChecked: true }, { isChecked: false }],
            },
            { kind: "paragraph", children: [text("more")] },
          ],
        },
        { blocks: [{ kind: "paragraph" }, { kind: "code", text: "code" }] },
      ],
    })
  })

  it("reads tables, with missing cells and a bar inside a cell", () => {
    expect(readMarkdown("| a | b |\n|:-:|--:|\n| x \\| y |\n\nend")).toEqual([
      {
        kind: "table",
        columns: ["center", "end"],
        head: [[text("a")], [text("b")]],
        rows: [[[text("x | y")], []]],
      },
      { kind: "paragraph", children: [text("end")] },
    ])
  })

  it("reads quotes and stops nesting at a limit", () => {
    const depth = (blocks: readonly Block[]): number => {
      const [first] = blocks
      return first?.kind === "quote" ? 1 + depth(first.blocks) : 0
    }
    expect(depth(readMarkdown("> > a"))).toBe(2)
    expect(depth(readMarkdown(`${"> ".repeat(500)}a`))).toBe(6)
  })
})

describe("readInline", () => {
  it("reads emphasis, code, strike and breaks", () => {
    expect(readInline("**a *b*** `c*d` ~~e~~  \nf<br>g")).toEqual([
      {
        kind: "strong",
        children: [text("a "), { kind: "emphasis", children: [text("b")] }],
      },
      text(" "),
      { kind: "code", text: "c*d" },
      text(" "),
      { kind: "strike", children: [text("e")] },
      text("  "),
      { kind: "break" },
      text("f"),
      { kind: "break" },
      text("g"),
    ])
  })

  it("leaves names, sums and lone marks alone", () => {
    for (const plain of ["snake_case_name", "2 * 3 * 4", "a ** b", "[x] `y"]) {
      expect(inside(readInline(plain))).toBe(plain)
      expect(readInline(plain).every(({ kind }) => kind === "text")).toBe(true)
    }
  })

  it("reads citations and links", () => {
    expect(
      readInline("ok [^a1] [t](https://a.test/x_(y)) https://b.test/z.")
    ).toEqual([
      text("ok "),
      { kind: "citation", mark: "a1" },
      text(" "),
      {
        kind: "link",
        address: "https://a.test/x_(y)",
        children: [text("t")],
        isImage: false,
      },
      text(" "),
      {
        kind: "link",
        address: "https://b.test/z",
        children: [text("https://b.test/z")],
        isImage: false,
      },
      text("."),
    ])
  })

  it("draws marks without an end only while text arrives", () => {
    expect(readInline("a **b", true)).toEqual([
      text("a "),
      { kind: "strong", children: [text("b")] },
    ])
    expect(inside(readInline("a **b"))).toBe("a **b")
  })
})

describe("hostile text", () => {
  it.each([
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "file:///etc/passwd",
    "vbscript:x",
    "//evil.test",
    "tauri://localhost",
    "ipc://localhost",
    " https:evil",
  ])("never makes a link to %s", (address) => {
    expect(linkAddress(address)).toBeNull()
    const blocks = readMarkdown(
      `[a](${address}) ![b](${address}) <a href="${address}">c</a>`
    )
    expect(
      addresses(blocks).filter((found) => !/^https?:/.test(found))
    ).toEqual([])
  })

  it("keeps HTML as text", () => {
    const html = '<img src=x onerror="alert(1)"><script>x</script>'
    expect(readMarkdown(html)).toEqual([
      { kind: "paragraph", children: [text(html)] },
    ])
  })

  it("turns an image into a link that loads nothing", () => {
    expect(readInline("see ![pic](https://evil.test/p.png)")).toEqual([
      text("see "),
      {
        kind: "link",
        address: "https://evil.test/p.png",
        children: [text("pic")],
        isImage: true,
      },
    ])
  })

  it.each([
    ["brackets", "["],
    ["closed brackets", "](]("],
    ["stars", "*a **b "],
    ["underscores", "_a __b "],
    ["backticks", "` `` ``` "],
    ["quotes", "> "],
    ["lists", "- "],
    ["bars", "|-"],
    ["bar lines", "|-|\n"],
    ["addresses", "https://a.b/)"],
    ["blank items", "- a\n\n\n"],
    ["fences", "```\n"],
    ["hashes", "# #"],
  ])("reads 200,000 characters of %s quickly", (_name, piece) => {
    const hostile = piece.repeat(Math.ceil(200_000 / piece.length))
    const started = performance.now()
    readMarkdown(hostile)
    expect(performance.now() - started).toBeLessThan(1_500)
  })
})

describe("MarkdownReader", () => {
  const PIECES = [
    "word ",
    "**",
    "*",
    "_",
    "`",
    "```",
    "```js\n",
    "\n",
    "\n\n",
    "- ",
    "  - ",
    "1. ",
    "> ",
    "# ",
    "| a | b |\n",
    "|---|---|\n",
    "[t](https://a.test)",
    "[^1]",
    "[",
    "](",
    "---\n",
    "\\",
    "\u202e",
    "~~",
  ]

  it("gives the same result however the text arrives", () => {
    for (let seed = 1; seed <= 400; seed += 1) {
      const next = random(seed)
      const reader = new MarkdownReader()
      let whole = ""
      for (let count = 0; count < 25; count += 1) {
        whole += PIECES[next(PIECES.length)] ?? ""
        reader.read(whole, true)
      }
      expect(reader.read(whole, false), JSON.stringify(whole)).toEqual(
        readMarkdown(whole)
      )
    }
  })

  it("keeps finished blocks as the same objects", () => {
    const reader = new MarkdownReader()
    const [first] = reader.read("one\n\ntwo\n\n\n", true)
    const again = reader.read("one\n\ntwo\n\n\nthree", true)
    expect(again[0]).toBe(first)
    expect(again).toHaveLength(3)
  })

  it("starts again when the text was replaced", () => {
    const reader = new MarkdownReader()
    reader.read("one\n\ntwo", true)
    expect(reader.read("other", false)).toEqual(readMarkdown("other"))
  })
})
