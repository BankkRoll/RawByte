import { readFileSync } from "node:fs"
import { runInNewContext } from "node:vm"
import { expect, test } from "vitest"

const read = (path: string) =>
  readFileSync(new URL(path, import.meta.url), "utf8")

const script = read("../../public/first-paint.js")

function paint(appearance: unknown, systemIsDark: boolean) {
  const result = { dark: undefined as boolean | undefined, density: "" }
  runInNewContext(script, {
    __RAWBYTE_APPEARANCE__: appearance,
    matchMedia: () => ({ matches: systemIsDark }),
    document: {
      documentElement: {
        classList: {
          toggle: (_name: string, isOn: boolean) => (result.dark = isOn),
        },
        dataset: {
          set density(value: string) {
            result.density = value
          },
        },
      },
    },
  })
  return result
}

test.each([
  [undefined, false, true, "compact"],
  [{ theme: "dark", density: "comfortable" }, false, true, "comfortable"],
  [{ theme: "light", density: "compact" }, true, false, "compact"],
  [{ theme: "system" }, true, true, "compact"],
  [{ theme: "system" }, false, false, "compact"],
  [{ theme: 7, density: "<b>" }, false, true, "compact"],
])("%j with a dark system %s", (appearance, system, dark, density) => {
  expect(paint(appearance, system)).toEqual({ dark, density })
})

test("the native window has the background token of each theme", () => {
  const styles = read("../../../../packages/ui/src/styles/globals.css")
  const shell = read("../../src-tauri/src/window.rs")
  const tokens = [...styles.matchAll(/--background:\s*([^;]+);/g)].map(
    ([, value]) => value
  )
  // oklch(0.145 0 0) is rgb(10, 10, 10).
  expect(new Set(tokens)).toEqual(new Set(["oklch(1 0 0)", "oklch(0.145 0 0)"]))
  expect(shell).toContain("DARK: Color = Color(10, 10, 10, 255)")
  expect(shell).toContain("LIGHT: Color = Color(255, 255, 255, 255)")
})
