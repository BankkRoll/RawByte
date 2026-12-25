/**
 * Lays out the bytes of a message as rows of text, without ever losing track of the bytes.
 *
 * Responsibilities: cut bytes into characters for a character set, break lines into rows of limited
 * width, and turn one row into runs that know which bytes they show. Laying out costs one pass over
 * the bytes and runs only for the loaded part. Runs are made only for rows on screen.
 */
import { isHidden, isLookAlike, labelOf } from "./untrusted-text.ts"

/** Character sets that the viewer can show, by the name that `TextDecoder` uses. */
export const CHARSETS = [
  "utf-8",
  "windows-1252",
  "iso-8859-2",
  "windows-1250",
  "windows-1251",
  "koi8-r",
  "windows-1253",
  "windows-1254",
  "windows-1255",
  "windows-1256",
  "shift_jis",
  "euc-jp",
  "euc-kr",
  "gbk",
  "gb18030",
  "big5",
  "utf-16le",
  "utf-16be",
] as const

/** Names one character set. */
export type Charset = (typeof CHARSETS)[number]

/** Bytes with the way to read them. */
export type MessageText = {
  bytes: Uint8Array
  /** Bytes at the start that are a message head. They are always read as UTF-8. */
  headLength: number
  charset: Charset
}

/** Where each row starts. */
export type RowLayout = {
  count: number
  /** First byte of each row, followed by the end of the last one. */
  starts: Uint32Array
  /** Number of the line that a row belongs to, counted from one. */
  lines: Uint32Array
}

/** A piece of a row. All its characters take the same number of bytes. */
export type Run = {
  /** First byte. */
  offset: number
  length: number
  text: string
  /** Bytes and UTF-16 units per character, to find the byte under the pointer. */
  unitBytes: number
  unitChars: number
  /** A label for something that is not visible, or not text. */
  isMark: boolean
}

const LINE_FEED = 0x0a
const CARRIAGE_RETURN = 0x0d
/** Columns that a tab takes. */
const TAB_WIDTH = 4

const DOUBLE_BYTE: ReadonlySet<Charset> = new Set<Charset>([
  "shift_jis",
  "euc-jp",
  "euc-kr",
  "gbk",
  "gb18030",
  "big5",
])

/** Returns the length of the valid UTF-8 character at a place, or 0 when the bytes are not one. */
export function utf8Length(bytes: Uint8Array, at: number, end: number): number {
  const first = bytes[at] ?? 0
  if (first < 0x80) return 1
  if (first < 0xc2 || first > 0xf4) return 0
  const length = first < 0xe0 ? 2 : first < 0xf0 ? 3 : 4
  if (at + length > end) return 0
  const second = bytes[at + 1] ?? 0
  // Overlong forms, surrogates and values above U+10FFFF are not UTF-8.
  const least = first === 0xe0 ? 0xa0 : first === 0xf0 ? 0x90 : 0x80
  const most = first === 0xed ? 0x9f : first === 0xf4 ? 0x8f : 0xbf
  if (second < least || second > most) return 0
  for (let index = at + 2; index < at + length; index += 1) {
    if (((bytes[index] ?? 0) & 0xc0) !== 0x80) return 0
  }
  return length
}

function unitLength(
  bytes: Uint8Array,
  at: number,
  end: number,
  charset: Charset
): number {
  if (charset === "utf-8") return Math.max(1, utf8Length(bytes, at, end))
  const first = bytes[at] ?? 0
  const second = bytes[at + 1] ?? 0
  if (charset === "utf-16le" || charset === "utf-16be") {
    const high = charset === "utf-16le" ? second : first
    const isPair = high >= 0xd8 && high < 0xdc
    return Math.min(end - at, isPair ? 4 : 2)
  }
  if (first < 0x81 || first === 0xff || !DOUBLE_BYTE.has(charset)) return 1
  if (charset === "shift_jis" && first >= 0xa0 && first < 0xe0) return 1
  // A second byte that cannot belong to the character stays a character of its own.
  if (at + 1 >= end || second < 0x30) return 1
  if (charset === "gb18030" && second < 0x40) return Math.min(end - at, 4)
  if (charset === "euc-jp" && first === 0x8f) return Math.min(end - at, 3)
  return second < 0x40 ? 1 : 2
}

const DECODERS = new Map<Charset, TextDecoder>()

function decode(bytes: Uint8Array, charset: Charset): string | null {
  let decoder = DECODERS.get(charset)
  if (!decoder) {
    decoder = new TextDecoder(charset, { fatal: true, ignoreBOM: true })
    DECODERS.set(charset, decoder)
  }
  try {
    return decoder.decode(bytes)
  } catch {
    return null
  }
}

const hexOf = (byte: number) => byte.toString(16).toUpperCase().padStart(2, "0")

type Shape = { text: string; width: number; isMark: boolean }

function shapeOf(character: string, showHidden: boolean): Shape {
  if (isHidden(character) || (showHidden && isLookAlike(character))) {
    const text = labelOf(character)
    return { text, width: text.length, isMark: true }
  }
  const code = character.codePointAt(0) ?? 0
  // East Asian characters and emoji take two columns.
  const isWide =
    code >= 0x1100 &&
    (code <= 0x115f ||
      (code >= 0x2e80 && code <= 0xa4cf) ||
      (code >= 0xac00 && code <= 0xd7a3) ||
      (code >= 0xf900 && code <= 0xfaff) ||
      (code >= 0xfe30 && code <= 0xfe6f) ||
      (code >= 0xff00 && code <= 0xff60) ||
      code >= 0x1f300)
  return { text: character, width: isWide ? 2 : 1, isMark: false }
}

function shapeOfUnit(
  unit: Uint8Array,
  charset: Charset,
  showHidden: boolean
): Shape {
  const character = decode(unit, charset)
  if (character === null || character === "") {
    const text = Array.from(unit, (byte) => `\\x${hexOf(byte)}`).join("")
    return { text, width: text.length, isMark: true }
  }
  if (character === "\t") {
    return {
      text: (showHidden ? "\u2192" : " ").padEnd(TAB_WIDTH),
      width: TAB_WIDTH,
      isMark: showHidden,
    }
  }
  return shapeOf(character, showHidden)
}

// PERF: Binary data has a character like this at almost every byte, and decoding each one alone
// would take seconds for a megabyte.
const SHAPES = new Map<string, Map<number, Shape>>()
const MOST_SHAPES = 50_000

/** Returns what to draw for the character at a place that is not printable ASCII. */
function unusualShape(
  bytes: Uint8Array,
  at: number,
  length: number,
  charset: Charset,
  shapes: Map<number, Shape>,
  showHidden: boolean
): Shape {
  let key = length
  for (let index = at; index < at + length; index += 1) {
    key = key * 256 + (bytes[index] ?? 0)
  }
  const known = shapes.get(key)
  if (known) return known
  const shape = shapeOfUnit(
    bytes.subarray(at, at + length),
    charset,
    showHidden
  )
  if (shapes.size >= MOST_SHAPES) shapes.clear()
  shapes.set(key, shape)
  return shape
}

function shapesFor(charset: Charset, showHidden: boolean): Map<number, Shape> {
  const name = `${charset} ${String(showHidden)}`
  const found = SHAPES.get(name) ?? new Map<number, Shape>()
  SHAPES.set(name, found)
  return found
}

const isPrintable = (byte: number) => byte >= 0x20 && byte < 0x7f

/** ASCII bytes stand for themselves except in these. */
const isWideSet = (charset: Charset) => charset.startsWith("utf-16")

/**
 * Breaks a message into rows.
 *
 * @param message The loaded bytes.
 * @param columns Widest row, in characters. Longer lines continue on the next row, so one line of
 *   10 MB is as cheap to draw as a short one.
 * @param showHidden Whether spaces, line ends and look-alike letters get labels, which are wider.
 */
export function layoutRows(
  message: MessageText,
  columns: number,
  showHidden: boolean
): RowLayout {
  const { bytes, headLength } = message
  const size = bytes.length
  const widest = Math.max(16, columns)
  const headShapes = shapesFor("utf-8", showHidden)
  const bodyShapes = shapesFor(message.charset, showHidden)
  let starts = new Uint32Array(1024)
  let lines = new Uint32Array(1024)
  let count = 0
  let line = 1
  const startRow = (offset: number) => {
    if (count + 1 >= starts.length) {
      const longer = new Uint32Array(starts.length * 2)
      longer.set(starts)
      starts = longer
      const longerLines = new Uint32Array(lines.length * 2)
      longerLines.set(lines)
      lines = longerLines
    }
    starts[count] = offset
    lines[count] = line
    count += 1
  }

  startRow(0)
  let width = 0
  let at = 0
  while (at < size) {
    const isHead = at < headLength
    const charset = isHead ? "utf-8" : message.charset
    const limit = isHead ? headLength : size
    const byte = bytes[at] ?? 0
    let length = 1
    let isLineEnd = byte === LINE_FEED
    let columnsUsed = 1
    if (isWideSet(charset) || !isPrintable(byte)) {
      length = unitLength(bytes, at, limit, charset)
      if (isWideSet(charset)) {
        const low = charset === "utf-16le" ? at : at + 1
        isLineEnd =
          length === 2 &&
          bytes[low] === LINE_FEED &&
          bytes[charset === "utf-16le" ? at + 1 : at] === 0
      }
      const isReturn =
        length === 1 && byte === CARRIAGE_RETURN && bytes[at + 1] === LINE_FEED
      if (!isLineEnd && !isReturn) {
        columnsUsed = unusualShape(
          bytes,
          at,
          length,
          charset,
          isHead ? headShapes : bodyShapes,
          showHidden
        ).width
      }
    }
    if (isLineEnd) {
      at += length
      line += 1
      width = 0
      startRow(at)
      continue
    }
    if (width + columnsUsed > widest && width > 0) {
      startRow(at)
      width = 0
    }
    width += columnsUsed
    at += length
  }
  // The end of a last line feed is not another line.
  if (count > 1 && starts[count - 1] === size) count -= 1
  starts[count] = size
  return { count, starts, lines }
}

/** Finds the row that shows a byte. */
export function rowAt(layout: RowLayout, offset: number): number {
  let low = 0
  let high = layout.count - 1
  while (low < high) {
    const middle = (low + high + 1) >> 1
    if ((layout.starts[middle] ?? 0) <= offset) low = middle
    else high = middle - 1
  }
  return low
}

/**
 * Makes the runs of one row.
 *
 * @param message The loaded bytes.
 * @param start First byte of the row.
 * @param end The byte after its last one.
 * @param showHidden Whether spaces, line ends and look-alike letters get labels.
 */
export function runsOf(
  message: MessageText,
  start: number,
  end: number,
  showHidden: boolean
): Run[] {
  const { bytes, headLength } = message
  const isHead = start < headLength
  const charset = isHead ? "utf-8" : message.charset
  const shapes = shapesFor(charset, showHidden)
  const runs: Run[] = []
  const add = (offset: number, length: number, shape: Shape) => {
    const last = runs.at(-1)
    if (
      last &&
      !last.isMark &&
      !shape.isMark &&
      last.unitBytes === length &&
      last.unitChars === shape.text.length
    ) {
      last.text += shape.text
      last.length += length
      return
    }
    runs.push({
      offset,
      length,
      text: shape.text,
      unitBytes: length,
      unitChars: shape.text.length,
      isMark: shape.isMark,
    })
  }

  let at = start
  while (at < end) {
    const byte = bytes[at] ?? 0
    if (!isWideSet(charset) && isPrintable(byte)) {
      const isMarkedSpace = showHidden && byte === 0x20
      add(at, 1, {
        text: isMarkedSpace ? "\u00b7" : String.fromCharCode(byte),
        width: 1,
        isMark: isMarkedSpace,
      })
      at += 1
      continue
    }
    const length = unitLength(bytes, at, end, charset)
    const isWide = isWideSet(charset)
    const code = isWide
      ? length === 2
        ? charset === "utf-16le"
          ? (bytes[at] ?? 0) | ((bytes[at + 1] ?? 0) << 8)
          : ((bytes[at] ?? 0) << 8) | (bytes[at + 1] ?? 0)
        : -1
      : byte
    const rest = end - at - length
    const isLineEnd = code === LINE_FEED && rest === 0
    const isReturnBeforeEnd =
      code === CARRIAGE_RETURN &&
      rest === length &&
      bytes[isWide && charset === "utf-16be" ? end - 1 : at + length] ===
        LINE_FEED
    if (isLineEnd || isReturnBeforeEnd) {
      if (showHidden) {
        const text = isLineEnd ? "\\n" : "\\r"
        add(at, length, { text, width: 2, isMark: true })
      }
    } else {
      add(
        at,
        length,
        unusualShape(bytes, at, length, charset, shapes, showHidden)
      )
    }
    at += length
  }
  return runs
}

/** A range of bytes with a way to draw it. */
export type StyledRange = { start: number; end: number; style: string }

/** Cuts runs at the edges of ranges, so that each piece has one style. Later ranges win. */
export function styleRuns(
  runs: readonly Run[],
  ranges: readonly StyledRange[]
): (Run & { styles: string[] })[] {
  return runs.flatMap((run) => {
    const end = run.offset + run.length
    const near = ranges.filter(
      (range) => range.start < end && range.end > run.offset
    )
    if (near.length === 0) return [{ ...run, styles: [] }]
    const units = run.length / run.unitBytes
    const cuts = new Set([0, units])
    for (const range of near) {
      const from = Math.floor((range.start - run.offset) / run.unitBytes)
      const to = Math.ceil((range.end - run.offset) / run.unitBytes)
      if (from > 0) cuts.add(from)
      if (to < units) cuts.add(to)
    }
    const edges = [...cuts].sort((left, right) => left - right)
    return edges.slice(1).map((edge, index) => {
      const from = edges[index] ?? 0
      const offset = run.offset + from * run.unitBytes
      const length = (edge - from) * run.unitBytes
      return {
        ...run,
        offset,
        length,
        text: run.text.slice(from * run.unitChars, edge * run.unitChars),
        styles: near
          .filter(
            (range) => range.start < offset + length && range.end > offset
          )
          .map(({ style }) => style),
      }
    })
  })
}

/** Writes one row of a hex view: the bytes as numbers, and as ASCII where they are printable. */
export function hexRuns(
  bytes: Uint8Array,
  start: number,
  end: number
): { numbers: Run; ascii: Run } {
  const row = bytes.subarray(start, end)
  const run = { offset: start, length: row.length, unitBytes: 1, isMark: false }
  return {
    numbers: {
      ...run,
      unitChars: 3,
      text: Array.from(row, (byte) => `${hexOf(byte)} `).join(""),
    },
    ascii: {
      ...run,
      unitChars: 1,
      text: Array.from(row, (byte) =>
        isPrintable(byte) ? String.fromCharCode(byte) : "."
      ).join(""),
    },
  }
}
