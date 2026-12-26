import { readFileSync, readdirSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import sizes from "../src/data/picture-sizes.json"
import { pictureOf } from "../src/data/pictures.ts"

const folder = join(import.meta.dirname, "../public/pictures")

/** Reads the size of a lossy WebP file, which stands in the first frame. */
function sizeOf(name: string): [number, number] {
  const file = readFileSync(join(folder, name))
  const start = file.indexOf(Buffer.from([0x9d, 0x01, 0x2a]))
  if (file.toString("latin1", 8, 12) !== "WEBP" || start < 0) {
    throw new Error(`${name} is not a lossy WebP file`)
  }
  return [
    file.readUInt16LE(start + 3) & 0x3fff,
    file.readUInt16LE(start + 5) & 0x3fff,
  ]
}

describe("the pictures of the app", () => {
  const names = Object.keys(sizes)

  it.each(names)("%s exists in both themes with the stated size", (name) => {
    const { width, height, phone, text } = pictureOf(name)
    expect(text.length).toBeGreaterThan(40)
    for (const theme of ["dark", "light"]) {
      expect(sizeOf(`${name}-${theme}.webp`)).toEqual([width, height])
      expect(sizeOf(`${name}-${theme}@2x.webp`)).toEqual([
        width * 2,
        height * 2,
      ])
      expect(sizeOf(`${name}-${theme}-phone@2x.webp`)).toEqual([
        phone.width * 2,
        phone.height * 2,
      ])
    }
  })

  it("has no file that nothing names", () => {
    expect(readdirSync(folder)).toHaveLength(names.length * 6)
  })
})
