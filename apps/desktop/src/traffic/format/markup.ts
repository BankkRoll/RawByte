/**
 * Reads HTML and XML as a flat list of parts, for the formatted, tree and reading views.
 *
 * SECURITY: This never builds a document and never decides that markup is safe. Its results are
 * ranges of bytes that the views draw as text.
 */
import { ByteWriter } from "./bytes.ts"
import type { Formatted } from "./json.ts"

/** One part of markup, as a range of bytes. */
export type MarkupPart = {
  kind: "open" | "close" | "empty" | "text" | "note"
  start: number
  end: number
  /** Lowercase name of an element, or an empty string. */
  name: string
}

const LESS = 0x3c
const GREATER = 0x3e
const SLASH = 0x2f
const LONGEST_NAME = 64
const DEEPEST_INDENT = 32
const PARTS_PER_STEP = 200

const VOID = new Set(
  "area base br col embed hr img input link meta source track wbr".split(" ")
)
/** Elements whose content is not markup. */
const RAW = new Set(["script", "style", "textarea", "title"])

const isLetter = (byte: number) => {
  const lower = byte | 0x20
  return lower >= 0x61 && lower <= 0x7a
}
const isNameByte = (byte: number) =>
  isLetter(byte) ||
  (byte >= 0x30 && byte <= 0x3a) ||
  byte === 0x2d ||
  byte === 0x2e ||
  byte === 0x5f

function nameAt(bytes: Uint8Array, start: number): string {
  let end = start
  while (
    end - start < LONGEST_NAME &&
    end < bytes.length &&
    isNameByte(bytes[end] ?? 0)
  ) {
    end += 1
  }
  return String.fromCharCode(...bytes.subarray(start, end)).toLowerCase()
}

/** Returns the byte after a tag, or -1 when it never ends. Quoted text can hold `>`. */
function tagEnd(bytes: Uint8Array, start: number): number {
  let quote = 0
  for (let at = start; at < bytes.length; at += 1) {
    const byte = bytes[at] ?? 0
    if (quote !== 0) {
      if (byte === quote) quote = 0
    } else if (byte === GREATER) return at + 1
    else if (byte === 0x22 || byte === 0x27) quote = byte
  }
  return -1
}

const lowerOf = (byte: number) =>
  byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte

/** Finds lowercase text, whatever the case of the letters in the bytes. */
function indexOfText(bytes: Uint8Array, text: string, from: number): number {
  const first = text.charCodeAt(0)
  for (
    let at = bytes.indexOf(first, from);
    at >= 0;
    at = bytes.indexOf(first, at + 1)
  ) {
    let index = 1
    while (
      index < text.length &&
      lowerOf(bytes[at + index] ?? 0) === text.charCodeAt(index)
    ) {
      index += 1
    }
    if (index === text.length) return at
  }
  return -1
}

/**
 * Reads the parts in order.
 *
 * The time grows only with the size of the input: once something never ends, everything after it is
 * one piece of text.
 */
export function* markupParts(
  bytes: Uint8Array
): Generator<MarkupPart, undefined> {
  const size = bytes.length
  let at = 0
  let raw = ""
  while (at < size) {
    if (raw !== "") {
      const close = indexOfText(bytes, `</${raw}`, at)
      const end = close < 0 ? size : close
      if (end > at) yield { kind: "text", start: at, end, name: raw }
      at = end
      raw = ""
      continue
    }
    let open = bytes.indexOf(LESS, at)
    while (open >= 0) {
      const next = bytes[open + 1] ?? 0
      if (isLetter(next) || next === SLASH || next === 0x21 || next === 0x3f) {
        break
      }
      open = bytes.indexOf(LESS, open + 1)
    }
    const textEnd = open < 0 ? size : open
    if (textEnd > at) {
      yield { kind: "text", start: at, end: textEnd, name: "" }
      at = textEnd
      continue
    }
    const next = bytes[at + 1] ?? 0
    const isComment =
      next === 0x21 && bytes[at + 2] === 0x2d && bytes[at + 3] === 0x2d
    const commentEnd = isComment ? indexOfText(bytes, "-->", at + 4) : -1
    const end = isComment
      ? commentEnd < 0
        ? -1
        : commentEnd + 3
      : tagEnd(bytes, at + 1)
    if (end < 0) {
      yield { kind: "text", start: at, end: size, name: "" }
      return undefined
    }
    if (next === 0x21 || next === 0x3f) {
      yield { kind: "note", start: at, end, name: "" }
    } else if (next === SLASH) {
      yield { kind: "close", start: at, end, name: nameAt(bytes, at + 2) }
    } else {
      const name = nameAt(bytes, at + 1)
      const isEmpty = VOID.has(name) || bytes[end - 2] === SLASH
      yield { kind: isEmpty ? "empty" : "open", start: at, end, name }
      if (!isEmpty && RAW.has(name)) raw = name
    }
    at = end
  }
  return undefined
}

const isSpace = (byte: number) => byte === 0x20 || (byte >= 9 && byte <= 13)

/** Shrinks a range to the part without space around it. */
export function trimmed(
  bytes: Uint8Array,
  start: number,
  end: number
): [start: number, end: number] {
  let from = start
  let to = end
  while (from < to && isSpace(bytes[from] ?? 0)) from += 1
  while (to > from && isSpace(bytes[to - 1] ?? 0)) to -= 1
  return [from, to]
}

/** Puts every tag and every text on its own line. Only the space around text changes. */
export function* formatMarkup(
  input: Uint8Array
): Generator<undefined, Formatted> {
  const output = new ByteWriter()
  let depth = 0
  let count = 0
  for (const part of markupParts(input)) {
    count += 1
    if (count % PARTS_PER_STEP === 0) yield
    const [start, end] =
      part.kind === "text"
        ? trimmed(input, part.start, part.end)
        : [part.start, part.end]
    if (start === end) continue
    if (part.kind === "close") depth = Math.max(0, depth - 1)
    if (output.length > 0) output.byte(0x0a)
    output.fill(0x20, 2 * Math.min(depth, DEEPEST_INDENT))
    output.copy(input, start, end)
    if (part.kind === "open") depth += 1
  }
  return { bytes: output.finish(), brokenAt: null }
}
