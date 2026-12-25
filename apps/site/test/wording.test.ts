import { readFileSync } from "node:fs"
import { join } from "node:path"
import { beforeAll, describe, expect, it } from "vitest"

import { SCREENSHOT } from "../src/data/screenshot.ts"
import { renderSite, type OutputFile } from "../src/render.tsx"

/** Phrases that describe an unfinished product. The site describes the released one. */
const UNFINISHED = [
  /\b(?:early|active|under) development\b/i,
  /\bno (?:public )?release (?:yet|so far)\b/i,
  /\bnothing to download\b/i,
  /\b(?:what|which parts?) (?:works?|exists?|is built) (?:today|now|so far)\b/i,
  /\bexists? today\b/i,
  /\bcoming soon\b/i,
  /\b(?:for now|(?:a|in|the) (?:future|later) (?:version|release))\b/i,
  /\bpartly built\b/i,
  /\bnot (?:been )?(?:built|implemented|released|supported|available) yet\b/i,
  /\b(?:not yet|yet to be) (?:built|implemented|released|supported|available)\b/i,
  /\bdo(?:es)? not (?:exist|work) yet\b/i,
  /\b(?:is|are) (?:still )?(?:planned|meant) (?:for|to)\b/i,
  /\bplanned (?:features?|checks?|limits?|defaults?|formats?|groups?|for)\b/i,
  /\bwill be (?:able to|added|available|built|possible|supported)\b/i,
  /\bbuilt as (?:a )?librar(?:y|ies)\b/i,
  /\b(?:until|before|after|once|in|for) (?:the first release|version 1(?:\.0)+|v1(?:\.\d+)*)\b/i,
  /\bengine (?:is )?not connected\b/i,
  /\{(?:built|partial|planned)\}/,
]

let files: OutputFile[]

beforeAll(async () => {
  files = await renderSite(null)
}, 60_000)

/** What a reader or a search engine sees, without tags and code examples. */
const wordsOf = ({ contents }: OutputFile) =>
  contents
    .replace(/<(script|pre)\b.*?<\/\1>/gs, " ")
    .replace(/<meta [^>]*content="([^"]*)"[^>]*>/g, " $1 ")
    .replace(/<img [^>]*alt="([^"]*)"[^>]*>/g, " $1 ")
    .replace(/<[^>]*>/g, " ")
    .replace(/\s+/g, " ")

const findUnfinished = (text: string) =>
  UNFINISHED.flatMap((pattern) => pattern.exec(text)?.[0] ?? [])

describe("the wording", () => {
  it("never describes an unfinished product", () => {
    const pages = files.filter(({ path }) => path.endsWith(".html"))
    expect(pages.length).toBeGreaterThan(50)
    const found = pages.flatMap((file) =>
      findUnfinished(wordsOf(file)).map((text) => `${file.path}: ${text}`)
    )
    expect(found).toEqual([])
  })

  it.each([
    "It is in early development.",
    "There is no release yet",
    "What exists today",
    "This is not supported yet.",
    "The scanner is planned for later",
    "You will be able to export it",
    "once version 1.0 is out",
    "from v1.0.0 on and for v1.0.0",
  ])("finds: %s", (text) => {
    expect(findUnfinished(text)).not.toEqual([])
  })

  it.each([
    "GET /v1/orders in version 1 of the API",
    "Endpoints that nobody has tested yet",
    "The plan lists the planned requests",
    "You will be asked again",
    "Known issues are fixed in the latest release",
  ])("allows: %s", (text) => {
    expect(findUnfinished(text)).toEqual([])
  })
})

describe("the screenshot", () => {
  it.each(Object.values(SCREENSHOT.files))("%s has the stated size", (file) => {
    const png = readFileSync(join(import.meta.dirname, "../public", file))
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([
      SCREENSHOT.width,
      SCREENSHOT.height,
    ])
  })
})
