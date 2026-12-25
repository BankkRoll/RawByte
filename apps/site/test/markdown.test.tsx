import { renderToStaticMarkup } from "react-dom/server"
import { beforeAll, describe, expect, it } from "vitest"

import { BASE_PATH } from "../site.config.ts"
import { parsePage, searchEntries, sortPages } from "../src/content/pages.ts"
import { createHighlight, type Highlight } from "../src/markdown/highlight.ts"
import { Markdown } from "../src/markdown/markdown.tsx"

let highlight: Highlight

beforeAll(async () => {
  highlight = await createHighlight()
})

const parse = (body: string, file = "start/page.md", order = 1) =>
  parsePage(
    file,
    `---\ntitle: Page\ndescription: About it.\nsection: Start\norder: ${order}\n---\n${body}`
  )

const render = (body: string) =>
  renderToStaticMarkup(<Markdown page={parse(body)} highlight={highlight} />)

describe("Markdown", () => {
  it("adds the base path to internal links and leaves others alone", () => {
    expect(render("[a](/docs/start/x/#y)")).toContain(
      `href="${BASE_PATH}docs/start/x/#y"`
    )
    expect(render("[a](https://example.com/)")).toContain(
      'href="https://example.com/"'
    )
  })

  it.each([
    ["a relative link", "[a](x.md)"],
    ["a link that runs a script", "[a](javascript:alert)"],
    ["a link without a scheme", "[a](//example.com)"],
    ["raw HTML", "<b>x</b>"],
    ["an HTML block", "<script>x</script>"],
    ["an image", "![x](/x.png)"],
    ["an unknown callout", "> [!TIP]\n> x"],
    ["an unknown language", "```cobol\nx\n```"],
    ["a block without a language", "```\nx\n```"],
    ["an entity", "a &nbsp; b"],
    ["a first-level heading", "# x"],
    ["a heading inside a list", "- ## x"],
  ])("refuses %s", (_name, body) => {
    expect(() => render(body)).toThrow()
  })

  it("escapes text and code", () => {
    expect(render("a < b `<script>`")).toBe(
      "<p>a &lt; b <code>&lt;script&gt;</code></p>"
    )
  })

  it("keeps code as written, whatever colors it gets", () => {
    const code = '# a\necho "{{name}}" && ls\n\nx'
    const text = render(`\`\`\`bash\n${code}\n\`\`\``)
      .replace(/<button.*/, "")
      .replace(/<[^>]*>/g, "")
      .replaceAll("&quot;", '"')
      .replaceAll("&amp;", "&")
    expect(text).toBe(code)
    expect(render("```bash\necho hi\n```")).not.toContain("style=")
  })

  it("renders callouts", () => {
    const html = render("> [!WARNING]\n> Be **careful**.\n>\n> - x")
    expect(html).toContain('data-kind="warning"')
    expect(html).toContain("<strong>careful</strong>")
    expect(html).not.toContain("[!")
  })

  it("keeps escaped pipes inside tables", () => {
    const html = render("| a |\n| --- |\n| `x \\| y` |")
    expect(html).toContain("<code>x | y</code>")
  })
})

describe("the parts", () => {
  it("numbers steps and keeps parts inside them", () => {
    const html = render(
      "::::steps\n## One\n\nText\n\n:::result\nA row.\n:::\n\n## Two\n::::"
    )
    expect(html).toMatch(/^<ol class="steps"><li><h2 id="one">/)
    expect(html).toContain("You should see")
    expect(html.match(/<li>/g)).toHaveLength(2)
  })

  it("renders keys, facts, pairs and details", () => {
    expect(render("Press [[Mod+R]].")).toContain(">Cmd+R</kbd>")
    expect(render(":::facts\n- **Name** Text\n:::")).toMatch(
      /<dt>Name<\/dt><dd>\s*Text<\/dd>/
    )
    const code = "```json\n{}\n```"
    expect(render(`:::pair Left | Right\n${code}\n\n${code}\n:::`)).toMatch(
      />Left<.*>Right</s
    )
    expect(render(":::details More\nText\n:::")).toContain(
      "<summary>More</summary>"
    )
  })

  it("shows every system without scripts", () => {
    const html = render(
      "::::tabs\n:::tab Windows\nA\n:::\n:::tab macOS\nB\n:::\n:::tab Linux\nC\n:::\n::::"
    )
    for (const text of ["<p>A</p>", "<p>B</p>", "<p>C</p>"]) {
      expect(html).toContain(text)
    }
  })

  it("gives rows an address below a filter", () => {
    const table = "| a | b |\n| --- | --- |\n| `host` | x |"
    expect(render(`:::filter fields\n## Group\n\n${table}\n:::`)).toContain(
      'id="row-host"'
    )
    expect(render(table)).not.toContain('id="row-host"')
  })

  it("adds a filter to a long table", () => {
    const table = (rows: number) => `| a |\n| --- |\n${"| x |\n".repeat(rows)}`
    expect(render(table(14))).not.toContain("<input")
    expect(render(table(15))).toContain("<input")
  })

  it.each([
    ["an unknown part", ":::note\nx\n:::"],
    ["a part without an end", ":::result\nx"],
    ["a missing label", ":::details\nx\n:::"],
    ["a label that is not used", ":::result x\nx\n:::"],
    ["steps without a heading", ":::steps\nx\n:::"],
    ["a missing system", "::::tabs\n:::tab Windows\nx\n:::\n::::"],
    ["a fact without a name", ":::facts\n- x\n:::"],
    ["one half of a pair", ":::pair A | B\n```json\n{}\n```\n:::"],
    ["an unknown picture", ":::figure none\nx\n:::"],
    ["an unknown drawing", ":::diagram none\nx\n:::"],
    ["a picture without a caption", ":::figure traffic\n:::"],
  ])("refuse %s", (_name, body) => {
    expect(() => render(body)).toThrow()
  })
})

describe("pages", () => {
  it("gives headings the anchors that GitHub gives them", () => {
    const { headings } = parse(
      "## What's `a_b`\n\n## Same\n\n### Same\n\n## A - b"
    )
    expect(headings.map(({ id }) => id)).toEqual([
      "whats-a_b",
      "same",
      "same-1",
      "a---b",
    ])
  })

  it("names the file in every error", () => {
    expect(() => parse("# x", "start/bad.md")).toThrow("start/bad.md: ")
    expect(() => parse("", "concepts/page.md")).toThrow("folder")
    expect(() => parse("", "start/Bad Name.md")).toThrow("folder")
  })

  it("refuses two pages in one place", () => {
    const pages = [parse("", "start/a.md"), parse("", "start/b.md")]
    expect(() => sortPages(pages)).toThrow("same order")
  })

  it("splits the search index at headings", () => {
    const entries = searchEntries(
      parse("Intro\n\n## One\n\nText `code`"),
      "Start"
    )
    expect(
      entries.map(({ path, heading, text }) => [path, heading, text])
    ).toEqual([
      ["/docs/start/page/", "", "About it. Intro"],
      ["/docs/start/page/#one", "One", "Text code"],
    ])
  })
})
