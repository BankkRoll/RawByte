import { describe, expect, it } from "vitest"

import { randomFrom } from "../test/random.ts"
import { rowWith } from "../test/rows.ts"
import { cellOf, jsonOf, spreadsheetOf, urlOf } from "./table.ts"

const FORMULAS = [
  "=1+1",
  "+1",
  "-1+cmd|' /C calc'!A0",
  "@SUM(A1)",
  " =1",
  "\t=1",
  "\r\n=1",
  "\uff1d1",
  "'=1",
  '"=1',
]

describe("spreadsheet cells", () => {
  it("never lets a value become a formula", () => {
    for (const formula of FORMULAS) {
      expect(cellOf(formula), formula).toMatch(/^(?:'|\\[trn])/)
    }
    expect(cellOf("/a=b")).toBe("/a=b")
    expect(cellOf(-5)).toBe("-5")
    expect(cellOf(null)).toBe("")
  })

  it("keeps every hostile value inside its cell", () => {
    const random = randomFrom(9)
    const letters = Array.from("=+-@\t\r\n\u2028\0'\" a1")
    for (let round = 0; round < 500; round += 1) {
      const value = Array.from(
        { length: random(12) },
        () => letters[random(letters.length)] ?? ""
      ).join("")
      const lines = spreadsheetOf([
        rowWith({ method: value, response_type: value }, { tags: [value] }),
      ]).split("\n")
      expect(lines).toHaveLength(2)
      const cells = lines[1]?.split("\t") ?? []
      expect(cells).toHaveLength(12)
      for (const cell of cells) expect(cell).not.toMatch(/^\s*[=+@]/)
    }
  })
})

describe("addresses", () => {
  it("writes them as they were sent", () => {
    expect(urlOf(rowWith({ host: "a.test", path: "/x", query: "q=1&r" }))).toBe(
      "https://a.test/x?q=1&r"
    )
    expect(urlOf(rowWith({ host: "::1", path: "/" }, { port: 8443 }))).toBe(
      "https://[::1]:8443/"
    )
  })

  it("encodes everything that is not plain", () => {
    expect(
      urlOf(rowWith({ host: "a.test", path: "/\u202E\n é", query: null }))
    ).toBe("https://a.test/%E2%80%AE%0A%20%C3%A9")
  })
})

it("writes an international host in its ASCII form, but never another host", () => {
  const urlWith = (host: string) => urlOf(rowWith({ host, path: "/" }))
  expect(urlWith("\u0430pple.test")).toBe("https://xn--pple-43d.test/")
  expect(urlWith("\u0430.test/@b.test")).toBe("https://%D0%B0.test/@b.test/")
})

it("writes JSON without a character that could hide", () => {
  const json = jsonOf([
    rowWith({ path: "/\u202E\u2028\x1b" }, { tags: ["\u202Etag"] }),
  ])
  expect(json).toMatch(/^[\x20-\x7e\n]*$/)
  expect(JSON.parse(json)).toMatchObject([
    { url: "https://app.test/%E2%80%AE%E2%80%A8%1B", tags: "\u202Etag" },
  ])
})
