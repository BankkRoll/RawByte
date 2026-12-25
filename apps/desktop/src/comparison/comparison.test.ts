import { describe, expect, it } from "vitest"

import { bytesOf, textOf } from "@/traffic/format/bytes"
import { randomFrom } from "@/traffic/test/random"

import { compareBytes, firstDifference, nextDifference } from "./bytes"
import {
  changedPart,
  compareLines,
  lineAt,
  type LineComparison,
  MAX_LINES,
} from "./lines"
import {
  compareStructure,
  type StructureKind,
  structureKind,
} from "./structure"

function finish<Result>(work: Generator<undefined, Result>): Result {
  for (;;) {
    const step = work.next()
    if (step.done) return step.value
  }
}

const lines = (left: string, right: string) =>
  finish(compareLines(bytesOf(left), bytesOf(right)))

/** Rebuilds one side from the rows, with the hidden equal lines filled in. */
function rebuild(comparison: LineComparison, side: "left" | "right"): string {
  const { rows } = comparison
  const found: string[] = []
  let last = -1
  for (const row of rows) {
    if (row.kind === "gap") {
      for (let index = 0; index < row.count; index += 1) {
        last += 1
        found.push(textOf(lineAt(comparison[side], last)))
      }
      continue
    }
    const index =
      side in row ? (row as Record<typeof side, number>)[side] : null
    if (index === null) continue
    expect(index).toBe(last + 1)
    last = index
    found.push(textOf(lineAt(comparison[side], index)))
  }
  return found.join("\n")
}

describe("comparison by lines", () => {
  it("lists what was removed, added and kept", () => {
    const { rows, added, removed } = lines("a\nb\nc", "a\nx\nc\nd")
    expect(rows).toEqual([
      { kind: "same", left: 0, right: 0 },
      { kind: "removed", left: 1, partner: 1 },
      { kind: "added", right: 1, partner: 1 },
      { kind: "same", left: 2, right: 2 },
      { kind: "added", right: 3, partner: null },
    ])
    expect([added, removed]).toEqual([2, 1])
  })

  it("can rebuild both values from its rows", () => {
    const random = randomFrom(7)
    for (let round = 0; round < 300; round += 1) {
      const some = () =>
        Array.from({ length: random(30) }, () => "abcd".charAt(random(4))).join(
          "\n"
        )
      const [left, right] = [some(), some()]
      const comparison = lines(left, right)
      expect(rebuild(comparison, "left")).toBe(left)
      expect(rebuild(comparison, "right")).toBe(right)
      if (left === right) expect(comparison.added).toBe(0)
    }
  })

  it("finds the shortest list of changes", () => {
    const { added, removed } = lines("a\nb\nc\na\nb\nb\na", "c\nb\na\nb\na\nc")
    expect(added + removed).toBe(5)
  })

  it("sees a different line end, a missing last line end and broken bytes", () => {
    expect(lines("a\r\nb", "a\nb").removed).toBe(1)
    expect(lines("a\n", "a").removed).toBe(1)
    const [left, right] = [Uint8Array.of(0xff), Uint8Array.of(0xfe)]
    expect(finish(compareLines(left, right)).added).toBe(1)
  })

  it("leaves out long runs of equal lines", () => {
    const same = Array.from({ length: 50 }, (_, index) => `line ${index}`)
    const { rows } = lines([...same, "x"].join("\n"), [...same, "y"].join("\n"))
    expect(rows[0]).toEqual({ kind: "gap", count: 47 })
    expect(rows).toHaveLength(6)
    expect(lines(same.join("\n"), same.join("\n")).rows).toHaveLength(1)
  })

  it("stops looking for single changes in values with nothing in common", () => {
    const many = (word: string) =>
      Array.from({ length: 3_000 }, (_, index) => `${word}${index}`).join("\n")
    const comparison = lines(many("a"), many("b"))
    expect(comparison.isRough).toBe(true)
    expect([comparison.added, comparison.removed]).toEqual([3_000, 3_000])
    expect(rebuild(comparison, "right")).toBe(many("b"))
  })

  it("says when a value has more lines than it reads", () => {
    const comparison = lines("\n".repeat(MAX_LINES + 5), "")
    expect(comparison.left.isCut).toBe(true)
    expect(comparison.left.starts).toHaveLength(MAX_LINES)
  })

  it("shows the changed part of a long line with whole characters", () => {
    const [left, right] = ["\u00e9", "\u00e8"].map((letter) =>
      bytesOf(`${"x".repeat(5_000)}${letter}${"y".repeat(5_000)}`)
    ) as [Uint8Array, Uint8Array]
    const part = changedPart(left, right, 40)
    expect(textOf(part.changed)).toBe("\u00e9")
    expect(part.before).toHaveLength(40)
    expect(part.after).toHaveLength(40)
    expect([part.isCutBefore, part.isCutAfter]).toEqual([true, true])
  })
})

describe("comparison by bytes", () => {
  it("counts every place that differs", () => {
    const [left, right] = [bytesOf("abcdef"), bytesOf("abXdeYgh")]
    expect(finish(compareBytes(left, right))).toEqual({ count: 4, first: 2 })
    expect(nextDifference(left, right, 3)).toBe(5)
    expect(nextDifference(left, right, 7)).toBe(7)
    expect(nextDifference(left, right, 8)).toBeNull()
    expect(firstDifference(left, left)).toBeNull()
  })
})

describe("comparison by structure", () => {
  const compare = (left: string, right: string, kind: StructureKind = "json") =>
    finish(compareStructure(kind, bytesOf(left), bytesOf(right)))

  it("ignores spacing, order of names and the spelling of text", () => {
    expect(
      compare('{"a":1,"b":["\\u0041"]}', '{ "b": ["A"],\n "a": 1 }')
    ).toEqual({ differences: [], hasMore: false })
  })

  it("names the place of each difference", () => {
    expect(
      compare('{"a":{"x/y":1},"b":[1,2]}', '{"a":{"x/y":2},"b":[1],"c":{}}')
    ).toEqual({
      differences: [
        { path: "/a/x~1y", values: ["1", "2"] },
        { path: "/b/1", values: ["2", null] },
        { path: "/c", values: [null, "{}"] },
      ],
      hasMore: false,
    })
  })

  it("keeps long numbers, long values and repeated names apart", () => {
    const { differences } = compare(
      '{"id":9007199254740993,"a":1,"a":2}',
      '{"id":9007199254740992,"a":1,"a":3}'
    ) as { differences: unknown[] }
    expect(differences).toHaveLength(2)
    const long = "x".repeat(1_000)
    expect(compare(`["${long}a"]`, `["${long}b"]`)).toMatchObject({
      differences: [{ path: "/0" }],
    })
  })

  it("never guesses at broken input", () => {
    for (const broken of [
      '{"a":1 "b":2}',
      '{"a":1,}',
      "[1,]",
      "[1",
      "[1]]",
      '{"a"}',
      "[1}",
      "{1:2}",
      '["\\x"]',
      "",
    ]) {
      expect(compare("[]", broken), broken).toEqual({
        side: 1,
        problem: "broken",
      })
    }
  })

  it("refuses input that is too deep or too large", () => {
    const deep = "[".repeat(500) + "]".repeat(500)
    expect(compare(deep, "[]")).toEqual({ side: 0, problem: "large" })
    const large = `[${"1,".repeat(120_000)}1]`
    expect(compare("[]", large)).toEqual({ side: 1, problem: "large" })
  })

  it("compares forms after undoing their encoding", () => {
    expect(compare("a=1&b=%41+B", "b=A%20B&a=2", "form")).toEqual({
      differences: [{ path: "/a", values: ["1", "2"] }],
      hasMore: false,
    })
  })

  it("recognizes only JSON and forms", () => {
    const kinds = [' {"a":1}', "a=1&b=2", "plain text", "", "<a href=x>"]
    expect(kinds.map((text) => structureKind(bytesOf(text)))).toEqual([
      "json",
      "form",
      null,
      null,
      null,
    ])
  })
})
