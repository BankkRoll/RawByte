import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { contrast, parseColor, readTokens } from "./contrast.ts"

const STYLES = join(import.meta.dirname, "../src/styles")
const css = readFileSync(join(STYLES, "globals.css"), "utf8")
const light = readTokens(css, ":root")
const dark = readTokens(css, ".dark")

const TEXT = 4.5
const CONTROL = 3

const SURFACES = [
  "background",
  "card",
  "popover",
  "muted",
  "accent",
  "sidebar",
  "sidebar-accent",
] as const

/** Colors that carry text on any surface of the app. */
const TEXT_COLORS = [
  "foreground",
  "muted-foreground",
  "severity-critical",
  "severity-high",
  "severity-medium",
  "severity-low",
  "severity-info",
  "success",
  "warning",
  "info",
  "scope-in",
  "scope-out",
  "scope-expiring",
  "scope-expired",
  "method-read",
  "method-write",
  "method-delete",
  "method-other",
  "diff-added",
  "diff-removed",
  "diff-changed",
  "syntax-key",
  "syntax-string",
  "syntax-number",
  "syntax-keyword",
  "syntax-comment",
] as const

/** Pairs measured when the theme was approved: front, back, dark ratio, light ratio. */
const APPROVED = [
  ["foreground", "background", 18.96, 19.79],
  ["muted-foreground", "background", 7.63, 5.28],
  ["muted-foreground", "muted", 5.83, 4.84],
  ["primary-foreground", "primary", 7.47, 5.68],
  ["sidebar-primary-foreground", "sidebar-primary", 7.47, 4.8],
  ["destructive", "background", 6.84, 4.76],
  ["ring", "background", 4.18, 3.95],
] as const

describe.each([
  ["dark", dark, 2],
  ["light", light, 3],
] as const)("%s theme", (_name, tokens, column) => {
  const ratio = (front: string, back: string) => {
    const [first, second] = [tokens.get(front), tokens.get(back)]
    if (first === undefined || second === undefined) {
      throw new Error(`missing token: ${front} or ${back}`)
    }
    return contrast(parseColor(first), parseColor(second))
  }

  it.each(APPROVED)("%s on %s keeps its approved contrast", (...pair) => {
    expect(ratio(pair[0], pair[1])).toBeCloseTo(pair[column], 1)
  })

  it.each(TEXT_COLORS.flatMap((text) => SURFACES.map((s) => [text, s])))(
    "%s is readable on %s",
    (text = "", surface = "") => {
      expect(ratio(text, surface)).toBeGreaterThanOrEqual(TEXT)
    }
  )

  it.each(["background", "card", "popover", "sidebar"])(
    "links and errors are readable on %s",
    (surface) => {
      expect(ratio("link", surface)).toBeGreaterThanOrEqual(TEXT)
      expect(ratio("destructive", surface)).toBeGreaterThanOrEqual(TEXT)
    }
  )

  it("text on a filled color is readable", () => {
    const filled = [...tokens.keys()].filter((name) =>
      tokens.has(`${name}-foreground`)
    )
    expect(filled).toContain("destructive")
    expect(filled).toContain("severity-critical")
    for (const name of filled) {
      expect(ratio(`${name}-foreground`, name), name).toBeGreaterThanOrEqual(
        TEXT
      )
    }
  })

  it.each(["background", "card", "popover", "sidebar"])(
    "focus outlines are visible on %s",
    (surface) => {
      expect(ratio("ring", surface)).toBeGreaterThanOrEqual(CONTROL)
      expect(ratio("sidebar-ring", surface)).toBeGreaterThanOrEqual(CONTROL)
    }
  )
})

it("both themes define the same colors", () => {
  const colors = [...light]
    .filter(([, value]) => value.startsWith("oklch"))
    .map(([name]) => name)
  expect([...dark.keys()].sort()).toEqual(colors.sort())
})

it("every color is available as a class", () => {
  for (const name of dark.keys()) {
    expect(css).toContain(`--color-${name}: var(--${name});`)
  }
})

it("only the token file holds color values and no stylesheet rounds a corner", () => {
  expect(light.get("radius")).toBe("0rem")
  for (const file of readdirSync(STYLES)) {
    const text = readFileSync(join(STYLES, file), "utf8")
    expect(text).not.toMatch(/border(?:-\w+)*-radius/)
    if (file !== "globals.css") {
      expect(text).not.toMatch(/#[0-9a-f]{3,8}\b|(?:rgb|hsl|oklch)a?\([\d.]/i)
    }
  }
})
