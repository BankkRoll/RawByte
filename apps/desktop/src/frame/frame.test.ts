import { describe, expect, it } from "vitest"

import { fitCount } from "./fit.ts"
import { windowSizeOf } from "./window-size.ts"

describe("windowSizeOf", () => {
  it.each([
    [480, "zoomed"],
    [959, "zoomed"],
    [960, "compact"],
    [1049, "compact"],
    [1050, "overlay"],
    [1199, "overlay"],
    [1200, "standard"],
    [1599, "standard"],
    [1600, "wide"],
    [2560, "wide"],
  ])("sorts %i into %s", (width, size) => {
    expect(windowSizeOf(width)).toBe(size)
  })
})

describe("fitCount", () => {
  const widths = [80, 60, 60]

  it("shows everything when it fits exactly", () => {
    expect(fitCount(widths, 208, 4, 28, 1)).toBe(3)
  })

  it("leaves room for the More button", () => {
    expect(fitCount(widths, 207, 4, 28, 1)).toBe(2)
    expect(fitCount(widths, 176, 4, 28, 1)).toBe(2)
    expect(fitCount(widths, 175, 4, 28, 1)).toBe(1)
  })

  it("never hides a pinned button", () => {
    expect(fitCount(widths, 10, 4, 28, 1)).toBe(1)
    expect(fitCount(widths, 10, 4, 28, 2)).toBe(2)
    expect(fitCount([], 10, 4, 28, 1)).toBe(0)
  })
})
