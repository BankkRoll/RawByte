import { beforeEach, describe, expect, it } from "vitest"

import { PressGuard, SETTLE_MS, type Sight } from "../src/lib/press-guard.ts"

const at = (now: number, change: Partial<Sight> = {}): Sight => ({
  now,
  x: 10,
  y: 10,
  isWatched: true,
  ...change,
})

describe("PressGuard", () => {
  let guard: PressGuard
  beforeEach(() => {
    guard = new PressGuard()
    guard.look(at(0))
  })

  it("accepts a press that began and ended after the wait", () => {
    guard.begin(at(SETTLE_MS))
    expect(guard.end(at(SETTLE_MS + 80), true)).toBe(true)
  })

  it("refuses a press that began too early, however late it ends", () => {
    guard.begin(at(SETTLE_MS - 1))
    expect(guard.end(at(SETTLE_MS * 5), true)).toBe(false)
  })

  it("refuses a pointer that was pressed elsewhere", () => {
    expect(guard.end(at(SETTLE_MS * 2), true)).toBe(false)
  })

  it("accepts assistive technology, which sends only the click", () => {
    expect(guard.end(at(SETTLE_MS * 2), false)).toBe(true)
    expect(new PressGuard().end(at(SETTLE_MS * 2), false)).toBe(false)
  })

  it("starts again when the buttons stand for something else", () => {
    guard.begin(at(SETTLE_MS))
    guard.restart()
    expect(guard.end(at(SETTLE_MS * 3), true)).toBe(false)
    guard.restart()
    expect(guard.look(at(SETTLE_MS * 4))).toBe(false)
    expect(guard.end(at(SETTLE_MS * 5), false)).toBe(true)
  })

  it("starts again when the buttons move", () => {
    guard.look(at(SETTLE_MS, { y: 40 }))
    guard.begin(at(SETTLE_MS + 10, { y: 40 }))
    expect(guard.end(at(SETTLE_MS + 20, { y: 40 }), true)).toBe(false)
    guard.begin(at(SETTLE_MS * 2, { y: 40 }))
    expect(guard.end(at(SETTLE_MS * 2, { y: 40 }), true)).toBe(true)
  })

  it("starts again when the window was not in front", () => {
    guard.look(at(SETTLE_MS, { isWatched: false }))
    guard.begin(at(SETTLE_MS + 5))
    expect(guard.end(at(SETTLE_MS + 60), true)).toBe(false)
  })

  it("refuses a key that is held down", () => {
    guard.begin(at(SETTLE_MS), true)
    expect(guard.end(at(SETTLE_MS + 10), false)).toBe(false)
  })

  it("uses up one press per answer", () => {
    guard.begin(at(SETTLE_MS))
    guard.end(at(SETTLE_MS), true)
    expect(guard.end(at(SETTLE_MS), true)).toBe(false)
  })
})
