import { describe, expect, it } from "vitest"

import { findProblems, isApproved, parseReport } from "./licenses.js"

describe("isApproved", () => {
  it.each([
    "MIT",
    "(MIT OR CC0-1.0)",
    "GPL-3.0-only OR MIT",
    "MIT AND ISC",
    "(GPL-2.0-only AND MIT) OR Apache-2.0",
  ])("accepts %s", (license) => {
    expect(isApproved(license)).toBe(true)
  })

  it.each([
    "",
    "Unknown",
    "GPL-3.0-only",
    "MIT AND GPL-3.0-only",
    "MIT GPL-3.0-only",
    "(MIT",
    "SEE LICENSE IN LICENSE.md",
  ])("rejects %s", (license) => {
    expect(isApproved(license)).toBe(false)
  })
})

describe("findProblems", () => {
  const shipped = { shipped: true }

  it("names each package with an unapproved license", () => {
    expect(
      findProblems(
        {
          MIT: [{ name: "fine", versions: ["1.0.0"] }],
          "BUSL-1.1": [{ name: "paid", versions: ["2.0.0"] }],
        },
        shipped
      )
    ).toEqual(["paid@2.0.0 uses BUSL-1.1"])
  })

  it("limits an exception to one package and license", () => {
    const font = { name: "@fontsource-variable/geist-mono", versions: ["1"] }
    expect(findProblems({ "OFL-1.1": [font] }, shipped)).toEqual([])
    expect(findProblems({ "GPL-3.0-only": [font] }, shipped)).toHaveLength(1)
    expect(
      findProblems({ "OFL-1.1": [{ name: "other" }] }, shipped)
    ).toHaveLength(1)
  })

  it("rejects a tool exception in the shipped app", () => {
    const report = { "BlueOak-1.0.0": [{ name: "minimatch" }] }
    expect(findProblems(report, { shipped: false })).toEqual([])
    expect(findProblems(report, shipped)).toHaveLength(1)
  })
})

describe("parseReport", () => {
  it("fails instead of passing an empty or unknown report", () => {
    expect(() => parseReport("{}")).toThrow(TypeError)
    expect(() => parseReport("[1]")).toThrow(TypeError)
    expect(() => parseReport('{"MIT":[{"version":"1"}]}')).toThrow(TypeError)
    expect(() => parseReport("No licenses found")).toThrow(SyntaxError)
  })
})
