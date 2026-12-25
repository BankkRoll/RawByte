import { describe, expect, it } from "vitest"

import { findProblems } from "../build/output-rules.ts"

const SITE = "https://example.com/base/"
const POLICY = '<meta http-equiv="Content-Security-Policy" content="x">'

const check = (html: string, others: Record<string, string> = {}) =>
  findProblems(
    new Map(
      Object.entries({
        "index.html": POLICY + html,
        "docs/index.html": `${POLICY}<h2 id="known">x</h2>`,
        ...others,
      })
    ),
    SITE
  )

describe("the check of the finished site", () => {
  it("accepts links to pages, anchors and other sites", () => {
    expect(
      check(
        '<link rel="canonical" href="https://example.com/base/"><p id="a"></p><a href="#a"></a><a href="/base/docs/#known"></a><a class="x" href="https://other.test/"></a><img srcset="/base/docs/ 1x, /base/ 2x" src="/base/docs/">'
      )
    ).toEqual([])
  })

  it.each([
    ["a remote script", '<script src="https://cdn.test/x.js"></script>'],
    ["a remote image", '<img alt="" src="//cdn.test/x.png">'],
    [
      "a remote image in the second attribute",
      '<source srcset="/base/docs/ 1x, https://cdn.test/x 2x" src="/base/docs/">',
    ],
    ["a missing image", '<img src="/base/docs/" srcset="/base/none.webp 2x">'],
    ["a remote style", '<link rel="stylesheet" href="https://cdn.test/x">'],
    ["embedded data", '<img src="data:image/png;base64,x">'],
    ["a missing page", '<a href="/base/none/"></a>'],
    ["a missing anchor", '<a href="/base/docs/#none"></a>'],
    ["a missing anchor on the same page", '<a href="#none"></a>'],
    ["a link without the base path", '<a href="/docs/"></a>'],
    ["an insecure link", '<a href="http://other.test/"></a>'],
    ["an inline style", '<p style="x"></p>'],
    ["an inline handler", '<p onclick="x"></p>'],
    ["an id that is used twice", '<p id="a"></p><p id="a"></p>'],
  ])("reports %s", (_name, html) => {
    expect(check(html)).toHaveLength(1)
  })

  it("reports a page without a policy, and remote addresses in other files", () => {
    const problems = check("", {
      "404.html": "",
      "a.css": "a{background:url(https://cdn.test/x)}",
      "a.js": 'fetch("https://cdn.test/x")',
      "sitemap.xml": "<loc>https://example.com/base/none/</loc>",
    })
    expect(problems).toHaveLength(4)
  })
})
