import { readFileSync, readdirSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { extractTokens, tokenValue } from "../build/tokens.ts"

const root = join(import.meta.dirname, "..")
const read = (path: string) => readFileSync(join(root, path), "utf8")
const styles = readdirSync(join(root, "src/styles")).map(
  (name) => [name, read(`src/styles/${name}`)] as const
)
const app = extractTokens(read("../../packages/ui/src/styles/globals.css"))

describe("the styles", () => {
  it.each(styles)("%s uses only colors of the app", (_name, css) => {
    expect(css).not.toMatch(
      /#[\da-f]{3,8}\b(?![^{]*\{)|\b(?:rgb|hsl|oklch)a?\(/i
    )
  })

  it.each(styles)("%s has no rounding, shadow or gradient", (_name, css) => {
    // A mask hides part of an element and paints nothing, so its gradient is never seen.
    const painted = css.replace(/^\s*mask-image:[^;]*;/gm, "")
    expect(painted).not.toMatch(/radius(?!: 0;)|shadow|gradient|blur/)
  })

  it("use only values that exist", () => {
    const css = styles.map(([, text]) => text).join("\n")
    const defined = [css, app.light]
      .flatMap((text) => [...text.matchAll(/^\s*--([\w-]+):/gm)])
      .map((match) => match[1])
    // A value with a fallback may be missing on purpose.
    const used = [...css.matchAll(/var\(--([\w-]+)\)/g)].map(
      (match) => match[1]
    )
    expect(used.filter((name) => !defined.includes(name))).toEqual([])
  })

  it("take light and dark values from the app", () => {
    expect(tokenValue(app.light, "background")).toBe("oklch(1 0 0)")
    expect(tokenValue(app.dark, "background")).toBe("oklch(0.145 0 0)")
    expect(() => extractTokens(":root {}")).toThrow("no :root block")
  })
})

describe("the brand mark", () => {
  it("is the icon of the app", () => {
    expect(read("public/icon.svg")).toBe(read("../desktop/public/icon.svg"))
  })
})
