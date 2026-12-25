/**
 * Turns HTML into plain blocks of text for the reading view.
 *
 * SECURITY: The result has only text and a few fixed kinds of block. No attribute, style, address or
 * element of the page reaches the interface, so there is nothing that could run, load or link.
 */
import { textOf } from "./bytes.ts"
import { markupParts } from "./markup.ts"

/** One block of the reading view. Its text comes from the target. */
export type Block = {
  kind: "heading" | "text" | "item" | "code" | "link" | "field" | "image"
  text: string
}

/** The readable content of a page. */
export type Reading = {
  title: string | null
  blocks: readonly Block[]
  isCut: boolean
}

const MAX_BLOCKS = 2_000
const LONGEST_BLOCK = 4_000
const PARTS_PER_STEP = 100

const HIDDEN = new Set([
  "script",
  "style",
  "template",
  "noscript",
  "svg",
  "math",
  "iframe",
  "object",
])
/** Elements that continue the line they are in. */
const INLINE = new Set(
  "abbr b bdi bdo cite code em font i kbd label mark q s samp small span strong sub sup time u var wbr".split(
    " "
  )
)
const FIELDS = new Set(["input", "textarea", "select", "button"])

const ENTITIES: ReadonlyMap<string, string> = new Map([
  ["amp", "&"],
  ["lt", "<"],
  ["gt", ">"],
  ["quot", '"'],
  ["apos", "'"],
  ["nbsp", " "],
])

/** Replaces the common character references. Unknown ones stay as they are written. */
export function decodeEntities(text: string): string {
  return text.replace(
    /&(?:#(\d{1,7})|#[xX]([\da-fA-F]{1,6})|([a-z]{2,4}));/g,
    (all, decimal?: string, hex?: string, name?: string) => {
      if (name !== undefined) return ENTITIES.get(name) ?? all
      const code = hex ? parseInt(hex, 16) : Number(decimal)
      return code > 0 && code <= 0x10ffff
        ? String.fromCodePoint(code)
        : "\ufffd"
    }
  )
}

/** Reads one attribute of a tag, or returns null. */
function attribute(tag: string, name: string): string | null {
  const pattern =
    /([^\s"'=<>/]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g
  // The first match is the name of the element.
  for (const match of [...tag.slice(0, 4_096).matchAll(pattern)].slice(1)) {
    if (match[1]?.toLowerCase() === name) {
      return decodeEntities(match[2] ?? match[3] ?? match[4] ?? "")
    }
  }
  return null
}

/** Reads the visible text of a page in order. */
export function* readPage(bytes: Uint8Array): Generator<undefined, Reading> {
  const blocks: Block[] = []
  let title: string | null = null
  let kind: Block["kind"] = "text"
  let text = ""
  let link: string | null = null
  let hiddenBy = ""
  let isCode = false
  let count = 0

  const finishBlock = () => {
    const clean = (isCode ? text : text.replace(/\s+/g, " ")).trim()
    if (clean !== "") blocks.push({ kind, text: clean.slice(0, LONGEST_BLOCK) })
    text = ""
  }

  for (const part of markupParts(bytes)) {
    count += 1
    if (count % PARTS_PER_STEP === 0) yield
    if (blocks.length >= MAX_BLOCKS) return { title, blocks, isCut: true }
    const { name } = part
    if (hiddenBy !== "") {
      if (part.kind === "close" && name === hiddenBy) hiddenBy = ""
      continue
    }
    if (part.kind === "note") continue
    const source = textOf(
      bytes.subarray(part.start, Math.min(part.end, part.start + 65_536))
    )
    if (part.kind === "text") {
      if (name === "title") title ??= decodeEntities(source).trim()
      else if (name === "" && text.length < LONGEST_BLOCK) {
        text += decodeEntities(source)
      }
      continue
    }
    const isStart = part.kind !== "close"
    if (isStart && HIDDEN.has(name)) {
      if (part.kind === "open") hiddenBy = name
      continue
    }
    if (INLINE.has(name) || name === "title") continue
    if (name === "a") {
      if (isStart) link = attribute(source, "href")
      else if (link !== null) {
        finishBlock()
        blocks.push({ kind: "link", text: link.slice(0, LONGEST_BLOCK) })
        link = null
      }
      continue
    }
    finishBlock()
    if (isStart && name === "img") {
      const alt = attribute(source, "alt") ?? ""
      const address = attribute(source, "src") ?? ""
      blocks.push({ kind: "image", text: [alt, address].join(" ").trim() })
      continue
    }
    if (isStart && FIELDS.has(name)) {
      const label = attribute(source, "name") ?? ""
      const type = attribute(source, "type") ?? name
      blocks.push({ kind: "field", text: `${type} ${label}`.trim() })
      continue
    }
    isCode = isStart && name === "pre"
    kind = !isStart
      ? "text"
      : /^h[1-6]$/.test(name)
        ? "heading"
        : name === "li"
          ? "item"
          : isCode
            ? "code"
            : "text"
  }
  finishBlock()
  return { title, blocks, isCut: false }
}
