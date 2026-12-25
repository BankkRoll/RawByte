import { describe, expect, it } from "vitest"

import { inert, piecesOf, shownHost } from "../src/lib/untrusted-text.ts"

const HOSTILE: readonly [name: string, text: string, shown: string][] = [
  ["right-to-left override", "a\u202Egpj.exe", "a\\u{202E}gpj.exe"],
  ["isolates", "\u2066x\u2069", "\\u{2066}x\\u{2069}"],
  ["zero width", "ad\u200Bmin\u200D\uFEFF", "ad\\u{200B}min\\u{200D}\\u{FEFF}"],
  ["terminal escape", "\x1B[2J\x07", "\\x1B[2J\\x07"],
  ["C1 control", "\x9B31m", "\\x9B31m"],
  ["line breaks", "a\r\nb\u2028c", "a\\r\\nb\\u{2028}c"],
  ["null", "a\0b", "a\\x00b"],
  ["soft hyphen", "pay\u00ADpal", "pay\\xADpal"],
  ["wide space", "a\u00A0b\u3000", "a\\xA0b\\u{3000}"],
  ["hidden tags", "x\u{E0041}", "x\\u{E0041}"],
  ["fillers", "\u3164\u115F\u2800", "\\u{3164}\\u{115F}\\u{2800}"],
  ["private use", "\uE000", "\\u{E000}"],
  ["half a pair", "\uD800x", "\\u{D800}x"],
  ["bytes that are not text", "\uFFFD", "\\u{FFFD}"],
]

describe("untrusted text", () => {
  it.each(HOSTILE)("labels %s", (_, text, shown) => {
    expect(inert(text)).toBe(shown)
  })

  it("labels every invisible character and leaves visible ones alone", () => {
    for (let code = 0; code < 0x30000; code += 1) {
      const character = String.fromCodePoint(code)
      const isInvisible =
        character !== " " &&
        /[\p{Cc}\p{Cf}\p{Zs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]/u.test(
          character
        )
      if (isInvisible) expect(inert(character)).toMatch(/^\\/)
    }
    for (const text of ["a b", "é", "日本", "עברית", "😀", "<b>&amp;"]) {
      expect(inert(text)).toBe(text)
    }
  })

  it("marks labels apart from the same characters typed by a target", () => {
    expect(piecesOf("\\x1B\x1B", 100).pieces).toEqual([
      { text: "\\x1B", isMark: false },
      { text: "\\x1B", isMark: true },
    ])
  })

  it("reads only the start of a huge value", () => {
    const start = performance.now()
    const { pieces, isCut } = piecesOf("\u202E".repeat(10_000_000), 1_000)
    expect(performance.now() - start).toBeLessThan(200)
    expect(pieces).toHaveLength(1_000)
    expect(isCut).toBe(true)
  })
})

describe("host names", () => {
  it("shows look-alike names in the form that is used on the wire", () => {
    expect(shownHost("\u0430pple.test")).toEqual({
      text: "xn--pple-43d.test",
      isInternational: true,
    })
    expect(shownHost("xn--pple-43d.test").isInternational).toBe(true)
    expect(shownHost("apple.test")).toEqual({
      text: "apple.test",
      isInternational: false,
    })
  })

  it("never drops a part of a broken name", () => {
    expect(shownHost("good.test/\u0430@evil.test").text).toBe(
      "good.test/\\u{430}@evil.test"
    )
    expect(shownHost("a\u202Eb").text).not.toMatch(/\u202E/)
    expect(shownHost("a b\n").text).toBe("a b\\n")
  })
})
