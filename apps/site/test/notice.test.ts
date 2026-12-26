import { beforeAll, describe, expect, it } from "vitest"

import { DOWNLOAD_URL, NOTICE } from "../site.config.ts"
import { renderSite, type OutputFile } from "../src/render.tsx"

let files: OutputFile[]
let pages: OutputFile[]

beforeAll(async () => {
  files = await renderSite(null)
  // The share image is a picture that is made from a page. It is not part of the finished site.
  pages = files.filter(
    ({ path }) => path.endsWith(".html") && !path.startsWith("share-image/")
  )
}, 60_000)

describe("every finished page", () => {
  it("has the notice once, between the skip link and the header", () => {
    expect(pages.length).toBeGreaterThan(80)
    const wrong = pages.filter(({ contents }) => {
      const parts = contents.split('<aside class="notice"')
      if (NOTICE === null) return parts.length !== 1
      const [before = "", after = ""] = parts
      return (
        parts.length !== 2 ||
        contents.split(NOTICE).length !== 2 ||
        !before.includes('class="skip"') ||
        before.includes("<header") ||
        !after.includes('<header class="header"')
      )
    })
    expect(wrong.map(({ path }) => path)).toEqual([])
  })

  it("leads to the page with all releases, never to a version or a file", () => {
    const addresses = files.flatMap(({ path, contents }) =>
      [
        ...contents.matchAll(
          /https:\/\/github\.com\/BankkRoll\/RawByte\/releases[^\s"'<>)]*/gi
        ),
      ].map(([address]) => ({ path, address }))
    )
    expect(addresses.length).toBeGreaterThan(pages.length)
    expect(addresses.filter(({ address }) => address !== DOWNLOAD_URL)).toEqual(
      []
    )
    expect(DOWNLOAD_URL).toBe("https://github.com/BankkRoll/RawByte/releases")
  })

  it("has a download link that leads there", () => {
    const wrong = pages.filter(({ contents }) => {
      const links = [...contents.matchAll(/<a\b[^>]*>(?:(?!<\/a>).)*<\/a>/gs)]
        .map(([link]) => link)
        .filter((link) => />\s*Download(?: Rawbyte)?\s*</.test(link))
      return (
        links.length === 0 ||
        links.some((link) => !link.includes(`href="${DOWNLOAD_URL}"`))
      )
    })
    expect(wrong.map(({ path }) => path)).toEqual([])
  })
})
