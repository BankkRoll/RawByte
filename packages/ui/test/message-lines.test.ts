import { describe, expect, it } from "vitest"

import {
  type Charset,
  hexRuns,
  layoutRows,
  type MessageText,
  rowAt,
  runsOf,
  styleRuns,
} from "../src/lib/message-lines.ts"
import { stylesOf } from "../src/lib/message-syntax.ts"

const bytesOf = (text: string) => new TextEncoder().encode(text)

const messageOf = (
  bytes: Uint8Array,
  charset: Charset = "utf-8",
  headLength = 0
): MessageText => ({ bytes, headLength, charset })

function show(message: MessageText, columns = 80, showHidden = false) {
  const layout = layoutRows(message, columns, showHidden)
  return Array.from({ length: layout.count }, (_, row) =>
    runsOf(
      message,
      layout.starts[row] ?? 0,
      layout.starts[row + 1] ?? 0,
      showHidden
    )
      .map(({ text }) => text)
      .join("")
  )
}

/** A repeatable source of numbers from 0 to 1. */
function randomFrom(seed: number) {
  let state = seed
  return () => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) & 0x7fffffff
    return state / 0x7fffffff
  }
}

describe("rows", () => {
  it("breaks at line ends and hides the usual ones", () => {
    expect(show(messageOf(bytesOf("a\r\nb\nc")))).toEqual(["a", "b", "c"])
    expect(show(messageOf(bytesOf("a\r\nb\n")), 80, true)).toEqual([
      "a\\r\\n",
      "b\\n",
    ])
    expect(show(messageOf(bytesOf("")))).toEqual([""])
  })

  it("always shows a carriage return that hides text in a terminal", () => {
    expect(show(messageOf(bytesOf("real\rfake\n")))).toEqual(["real\\rfake"])
  })

  it("covers every byte exactly once, whatever the bytes are", () => {
    const random = randomFrom(7)
    const charsets: Charset[] = [
      "utf-8",
      "windows-1252",
      "shift_jis",
      "euc-jp",
      "gb18030",
      "big5",
      "utf-16le",
      "utf-16be",
    ]
    for (let round = 0; round < 400; round += 1) {
      const size = Math.floor(random() * 200)
      const bytes = Uint8Array.from({ length: size }, () =>
        random() < 0.3 ? 10 + 3 * (random() < 0.5 ? 1 : 0) : random() * 256
      )
      const charset = charsets[round % charsets.length] ?? "utf-8"
      const message = messageOf(bytes, charset, Math.floor(random() * size))
      const layout = layoutRows(message, 20, round % 2 === 0)
      let next = 0
      for (let row = 0; row < layout.count; row += 1) {
        const start = layout.starts[row] ?? 0
        const end = layout.starts[row + 1] ?? 0
        expect(start).toBe(next)
        next = end
        let at = start
        for (const run of runsOf(message, start, end, true)) {
          expect(run.offset).toBe(at)
          expect(run.length % run.unitBytes).toBe(0)
          expect(run.text.length / run.unitChars).toBe(
            run.length / run.unitBytes
          )
          at += run.length
        }
        expect(at).toBe(end)
      }
      expect(next).toBe(size)
    }
  })

  it("draws one line of 1 MB in short rows", () => {
    const message = messageOf(new Uint8Array(1_048_576).fill(0x61))
    const layout = layoutRows(message, 1_024, false)
    expect(layout.count).toBe(1_024)
    expect(new Set(layout.lines.subarray(0, layout.count))).toEqual(
      new Set([1])
    )
  })

  it("lays out 1 MB of the worst bytes quickly", () => {
    const random = randomFrom(3)
    const noise = Uint8Array.from({ length: 1_048_576 }, () => random() * 256)
    const lines = new Uint8Array(1_048_576).fill(0x0a)
    for (const bytes of [noise, lines]) {
      for (const charset of ["utf-8", "gb18030"] as const) {
        const start = performance.now()
        layoutRows(messageOf(bytes, charset), 100, true)
        expect(performance.now() - start).toBeLessThan(1_500)
      }
    }
  })

  it("finds the row of a byte", () => {
    const layout = layoutRows(messageOf(bytesOf("ab\ncd\nef")), 80, false)
    expect([0, 2, 3, 5, 6, 7].map((at) => rowAt(layout, at))).toEqual([
      0, 0, 1, 1, 2, 2,
    ])
  })
})

describe("characters", () => {
  it("labels hostile characters and broken bytes", () => {
    const bytes = Uint8Array.from([
      ...bytesOf("\x1B[31m\u202Eab\u200B"),
      0xff,
      0xc0,
      0x80,
      0xed,
      0xa0,
      0x80,
    ])
    expect(show(messageOf(bytes))).toEqual([
      "\\x1B[31m\\u{202E}ab\\u{200B}\\xFF\\xC0\\x80\\xED\\xA0\\x80",
    ])
  })

  it("reads the body in its own character set and the head as UTF-8", () => {
    const head = bytesOf("X: \u00e9\r\n\r\n")
    const cases: [Charset, number[], string][] = [
      ["windows-1252", [0x80, 0xe9], "\u20ac\u00e9"],
      ["shift_jis", [0x93, 0xfa, 0x96, 0x7b], "\u65e5\u672c"],
      ["gbk", [0xd6, 0xd0], "\u4e2d"],
      ["euc-kr", [0xc7, 0xd1], "\ud55c"],
      ["utf-16le", [0x61, 0x00, 0x3d, 0xd8, 0x00, 0xde], "a\u{1F600}"],
      ["utf-16be", [0x00, 0x61], "a"],
    ]
    for (const [charset, body, text] of cases) {
      const bytes = Uint8Array.from([...head, ...body])
      const rows = show(messageOf(bytes, charset, head.length))
      expect(rows, charset).toEqual(["X: \u00e9", "", text])
    }
  })

  it("shows look-alike letters on request", () => {
    const message = messageOf(bytesOf("p\u0430y"))
    expect(show(message)).toEqual(["p\u0430y"])
    expect(show(message, 80, true)).toEqual(["p\\u{430}y"])
  })
})

describe("styles", () => {
  it("cuts runs at the edges of a range, also inside wide characters", () => {
    const message = messageOf(bytesOf("ab\u65e5\u672cc"))
    const pieces = styleRuns(runsOf(message, 0, 9, false), [
      { start: 1, end: 5, style: "hit" },
    ])
    expect(pieces.map(({ text, styles }) => [text, styles.join()])).toEqual([
      ["a", ""],
      ["b", "hit"],
      ["\u65e5", "hit"],
      ["\u672c", ""],
      ["c", ""],
    ])
  })

  it("colors keys and values, and survives broken input", () => {
    const line = bytesOf('{"a": "b\\"", "c": 1.5, true')
    const text = (start: number, end: number) =>
      new TextDecoder().decode(line.subarray(start, end))
    expect(
      stylesOf(line, 0, line.length, false, "json").map(
        ({ start, end, style }) => [text(start, end), style.slice(12)]
      )
    ).toEqual([
      ['"a"', "key"],
      ['"b\\""', "string"],
      ['"c"', "key"],
      ["1.5", "number"],
      ["true", "keyword"],
    ])
    for (const broken of ['"', '"\\', "<", "<!--", "</", ""]) {
      const bytes = bytesOf(broken)
      for (const syntax of ["json", "markup"] as const) {
        for (const range of stylesOf(bytes, 0, bytes.length, false, syntax)) {
          expect(range.end).toBeLessThanOrEqual(bytes.length)
        }
      }
    }
  })

  it("writes bytes as hex and ASCII", () => {
    const { numbers, ascii } = hexRuns(Uint8Array.from([0, 65, 255]), 0, 3)
    expect(numbers.text).toBe("00 41 FF ")
    expect(ascii.text).toBe(".A.")
  })
})
