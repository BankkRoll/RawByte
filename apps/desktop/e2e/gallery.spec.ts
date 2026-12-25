import { readdirSync } from "node:fs"

import { audit, expect, measure, test, THEMES, WIDTHS } from "./app-page.ts"

const COMPONENTS = readdirSync(
  new URL("../../../packages/ui/src/components", import.meta.url),
  { recursive: true, encoding: "utf8" }
)
  .filter((file) => file.endsWith(".tsx"))
  .map((file) => file.replace(/\.tsx$/, "").replaceAll("\\", "/"))

/** Samples that start open, and what must then be on screen. */
const OVERLAYS: Readonly<Record<string, string>> = {
  "alert-dialog": "[role=alertdialog]",
  combobox: "[role=listbox]",
  dialog: "[role=dialog]",
  drawer: "[role=dialog]",
  "dropdown-menu": "[role=menu]",
  "hover-card": "[data-slot=hover-card-content]",
  menubar: "[role=menu]",
  "navigation-menu": "[data-slot=navigation-menu-content]",
  popover: "[data-slot=popover-content]",
  select: "[role=listbox]",
  sheet: "[role=dialog]",
  sonner: "[data-sonner-toast]",
  tooltip: "[data-slot=tooltip-content]",
  "ai/model-selector": "[data-slot=popover-content]",
}

for (const theme of THEMES) {
  test(`every component and state in ${theme}`, async ({ page, open }) => {
    test.setTimeout(900_000)
    await open({ theme, hash: "#gallery" })
    await expect(page.locator("li a").first()).toBeVisible()
    const samples = await page.locator("li a").allInnerTexts()
    expect(samples).toEqual(expect.arrayContaining(COMPONENTS))
    expect(samples.length).toBeGreaterThan(COMPONENTS.length)

    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: 900 })
      for (const name of samples) {
        await page.evaluate((hash) => {
          location.hash = hash
        }, `#gallery/${name}`)
        await expect(page.locator(`[data-sample="${name}"]`)).toBeAttached()
        if (name === "context-menu") {
          await page.getByText("Right-click here").click({ button: "right" })
          await expect(page.getByRole("menu")).toBeVisible()
        }
        const overlay = OVERLAYS[name]
        if (overlay) await expect(page.locator(overlay).first()).toBeVisible()
        expect.soft(await measure(page), `${name} at ${width}`).toEqual([])
        if (width === 1440) {
          expect.soft(await audit(page), `${name} accessibility`).toEqual([])
          if (process.env.RAWBYTE_SHOTS) {
            await page.screenshot({
              path: `${process.env.RAWBYTE_SHOTS}/gallery-${theme}/${name}.png`,
            })
          }
        }
        if (name === "context-menu") await page.keyboard.press("Escape")
      }
    }
  })
}
