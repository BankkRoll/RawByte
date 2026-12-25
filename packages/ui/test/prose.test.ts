import { describe, expect, it } from "vitest"

import { copyableCode, countHidden, prosePieces } from "../src/lib/prose.ts"

const marks = (text: string) =>
  prosePieces(text)
    .filter(({ isMark }) => isMark)
    .map((piece) => piece.text)

describe("prosePieces", () => {
  it.each([
    "Plain text, with punctuation.",
    "caf\u00e9 \u4f60\u597d \u0645\u0631\u062d\u0628\u0627",
    "\u{1f469}\u200d\u{1f4bb} \u2764\ufe0f 1\ufe0f\u20e3 \u{1f1e9}\u{1f1ea}",
    "\u0645\u06cc\u200c\u062e\u0648\u0627\u0647\u0645",
    "10\u202f000\u00a0requests",
  ])("leaves ordinary writing alone: %s", (text) => {
    expect(marks(text)).toEqual([])
  })

  it("labels what hides or moves text", () => {
    expect(marks("a\u202eb\u200bc\u2066d\u0000e\u001b[2Jf\u{e0041}")).toEqual([
      "\\u{202E}",
      "\\u{200B}",
      "\\u{2066}",
      "\\x00",
      "\\x1B",
      "\\u{E0041}",
    ])
    expect(marks("ad\u200dmin")).toEqual(["\\u{200D}"])
  })
})

describe("copyableCode", () => {
  it("removes hidden characters and the line break that would run a command", () => {
    expect(copyableCode("curl a\u200b.test\u202e\n\n")).toBe("curl a.test")
    expect(copyableCode("a\n\tb\n")).toBe("a\n\tb")
    expect(copyableCode("a\rb\u001bc")).toBe("abc")
  })

  it("counts them", () => {
    expect(countHidden("a\n\tb")).toBe(0)
    expect(countHidden("a\u200b\u202e\r")).toBe(3)
  })
})
