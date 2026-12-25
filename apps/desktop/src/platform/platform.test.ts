import { expect, it, vi } from "vitest"

vi.stubGlobal("navigator", { userAgent: "" })
const { platformOf } = await import("./platform.ts")
const { parseAppearance } = await import("./appearance.ts")

it("recognizes the three systems", () => {
  expect(platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe(
    "windows"
  )
  expect(platformOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toBe(
    "macos"
  )
  expect(platformOf("Mozilla/5.0 (X11; Linux x86_64)")).toBe("linux")
})

it("reads outside data without trusting it", () => {
  expect(parseAppearance({ theme: "light", density: "comfortable" })).toEqual({
    theme: "light",
    density: "comfortable",
  })
  const fallback = { theme: "dark", density: "compact" }
  for (const value of [
    undefined,
    null,
    "light",
    {},
    { theme: "<script>", density: 3 },
    Object.create({ theme: "light" }),
  ]) {
    expect(parseAppearance(value)).toEqual(fallback)
  }
})
