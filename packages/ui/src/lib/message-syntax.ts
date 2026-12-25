/**
 * Colors for message text, one line at a time.
 *
 * Highlighting starts again at each line, so its cost depends only on what is on screen. It never
 * decides what a message means: a wrong color is the worst result of hostile input.
 */
import type { StyledRange } from "./message-lines.ts"

/** The kinds of text that get colors. */
export type Syntax = "json" | "markup" | "plain"

const STYLES = {
  key: "text-syntax-key",
  string: "text-syntax-string",
  number: "text-syntax-number",
  keyword: "text-syntax-keyword",
  comment: "text-syntax-comment",
} as const

const QUOTE = 0x22
const BACKSLASH = 0x5c

const isSpace = (byte: number) =>
  byte === 0x20 || byte === 0x09 || byte === 0x0d || byte === 0x0a
const isWord = (byte: number) =>
  (byte >= 0x30 && byte <= 0x39) ||
  (byte >= 0x41 && byte <= 0x5a) ||
  (byte >= 0x61 && byte <= 0x7a) ||
  byte === 0x2b ||
  byte === 0x2d ||
  byte === 0x2e

function headStyles(
  bytes: Uint8Array,
  start: number,
  end: number
): StyledRange[] {
  if (start === 0) {
    const space = bytes.subarray(start, end).indexOf(0x20)
    return space > 0
      ? [{ start, end: start + space, style: STYLES.keyword }]
      : []
  }
  const colon = bytes.subarray(start, end).indexOf(0x3a)
  return colon > 0 ? [{ start, end: start + colon, style: STYLES.key }] : []
}

function jsonStyles(
  bytes: Uint8Array,
  start: number,
  end: number
): StyledRange[] {
  const ranges: StyledRange[] = []
  let at = start
  while (at < end) {
    const byte = bytes[at] ?? 0
    const from = at
    at += 1
    if (byte === QUOTE) {
      while (at < end && bytes[at] !== QUOTE) {
        at += bytes[at] === BACKSLASH ? 2 : 1
      }
      at = Math.min(end, at + 1)
      let next = at
      while (next < end && isSpace(bytes[next] ?? 0)) next += 1
      const style = bytes[next] === 0x3a ? STYLES.key : STYLES.string
      ranges.push({ start: from, end: at, style })
    } else if (isWord(byte)) {
      while (at < end && isWord(bytes[at] ?? 0)) at += 1
      const style = byte >= 0x41 ? STYLES.keyword : STYLES.number
      ranges.push({ start: from, end: at, style })
    }
  }
  return ranges
}

function markupStyles(
  bytes: Uint8Array,
  start: number,
  end: number
): StyledRange[] {
  const ranges: StyledRange[] = []
  let at = start
  while (at < end) {
    const open = bytes.subarray(at, end).indexOf(0x3c)
    if (open < 0) break
    const from = at + open
    const close = bytes.subarray(from, end).indexOf(0x3e)
    at = close < 0 ? end : from + close + 1
    const isComment = bytes[from + 1] === 0x21
    let nameEnd = from + 1
    if (bytes[nameEnd] === 0x2f) nameEnd += 1
    while (nameEnd < at && isWord(bytes[nameEnd] ?? 0)) nameEnd += 1
    ranges.push(
      isComment
        ? { start: from, end: at, style: STYLES.comment }
        : { start: from, end: nameEnd, style: STYLES.key }
    )
  }
  return ranges
}

/**
 * Finds the colored parts of one line.
 *
 * @param bytes The loaded bytes.
 * @param start First byte of the line.
 * @param end The byte after the part that is on screen.
 * @param isHead Whether the line belongs to the head of the message.
 * @param syntax The kind of body.
 */
export function stylesOf(
  bytes: Uint8Array,
  start: number,
  end: number,
  isHead: boolean,
  syntax: Syntax
): StyledRange[] {
  if (isHead) return headStyles(bytes, start, end)
  if (syntax === "json") return jsonStyles(bytes, start, end)
  return syntax === "markup" ? markupStyles(bytes, start, end) : []
}
