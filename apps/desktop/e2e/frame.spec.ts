import type { Locator, Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { AREAS } from "../src/areas/areas.ts"
import { audit, expect, measure, test, THEMES, WIDTHS } from "./app-page.ts"

const boxOf = async (locator: Locator) => {
  await expect(locator).toBeVisible()
  const box = await locator.boundingBox()
  if (!box) throw new Error("not on screen")
  return box
}

const widthOf = async (locator: Locator) => (await boxOf(locator)).width

const topBar = (page: Page) => page.getByRole("banner")
const bottomBar = (page: Page) => page.getByRole("contentinfo")
const rail = (page: Page) =>
  page.getByRole("navigation", { name: en["rail.label"], exact: true })
const panel = (page: Page) =>
  page.getByRole("complementary", { name: en["panel.label"] })
const palette = (page: Page) => page.getByRole("dialog")
const tabs = (page: Page) =>
  page.getByRole("tablist", { name: en["workspace.tabs"] }).getByRole("tab")

async function runFromPalette(page: Page, action: string) {
  await page.keyboard.press("Control+k")
  await page.getByPlaceholder(en["palette.placeholder"]).fill(action)
  await page.getByRole("option", { name: action }).first().click()
  await expect(palette(page)).toBeHidden()
}

for (const theme of THEMES) {
  test(`every area at every width in ${theme}`, async ({ page, open }) => {
    test.setTimeout(600_000)
    await open({ theme })
    for (const area of AREAS) {
      await page.setViewportSize({ width: 1440, height: 900 })
      await runFromPalette(page, en[`action.go.${area}`])
      const tab = tabs(page).filter({ hasText: en[`area.${area}`] })
      await expect(tab).toHaveAttribute("aria-selected", "true")
      for (const width of WIDTHS) {
        await page.setViewportSize({ width, height: 900 })
        const views = page.getByRole("tablist", {
          name: en["workspace.views"].replace("{name}", en[`area.${area}`]),
        })
        const count = await views.getByRole("tab").count()
        for (let view = 0; view < Math.max(count, 1); view += 1) {
          if (count > 0) await views.getByRole("tab").nth(view).click()
          const label = `${area} view ${view} at ${width}`
          expect.soft(await measure(page), label).toEqual([])
          if (width === 1440 || width === 960) {
            expect.soft(await audit(page), `${label} axe`).toEqual([])
            if (process.env.RAWBYTE_SHOTS) {
              await page.screenshot({
                path: `${process.env.RAWBYTE_SHOTS}/areas-${theme}/${area}-${view}-${width}.png`,
              })
            }
          }
        }
      }
    }
  })
}

for (const density of ["compact", "comfortable"] as const) {
  test(`fits when zoomed to 200 percent, ${density}`, async ({
    page,
    open,
  }) => {
    test.setTimeout(300_000)
    await page.setViewportSize({ width: 480, height: 450 })
    await open({ density })
    for (const area of AREAS) {
      await runFromPalette(page, en[`action.go.${area}`])
      expect.soft(await measure(page), area).toEqual([])
      expect.soft(await audit(page), `${area} axe`).toEqual([])
      if (process.env.RAWBYTE_SHOTS) {
        await page.screenshot({
          path: `${process.env.RAWBYTE_SHOTS}/zoomed-${density}/${area}.png`,
        })
      }
    }
    await expect(
      page.getByRole("button", { name: en["action.scope.stopAll"] })
    ).toBeVisible()
    await page.keyboard.press("Control+b")
    await expect(rail(page)).toBeVisible()
    expect(await measure(page)).toEqual([])
    await page.keyboard.press("Control+j")
    await expect(panel(page)).toBeVisible()
    expect(await measure(page)).toEqual([])
  })
}

test("the frame has its exact sizes", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open()
  expect(await boxOf(topBar(page))).toEqual({
    x: 0,
    y: 0,
    width: 1440,
    height: 44,
  })
  expect(await boxOf(bottomBar(page))).toEqual({
    x: 0,
    y: 874,
    width: 1440,
    height: 26,
  })
  expect(await boxOf(rail(page))).toEqual({
    x: 0,
    y: 44,
    width: 200,
    height: 830,
  })
})

test("the sidebar collapses to icons and its button crosses the line", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open()
  const button = page.getByRole("button", {
    name: en["action.view.rail"],
    exact: true,
  })
  const project = rail(page).getByRole("button", { name: /^Project: / })
  const rightOf = async () => {
    const { x, width } = await boxOf(button)
    return x + width
  }
  expect(await rightOf()).toBe(192)
  await expect(button).toHaveAttribute("aria-expanded", "true")
  expect(await boxOf(project)).toMatchObject({ x: 0, y: 44, height: 35 })
  await expect(topBar(page).getByText(en["topBar.noProject"])).toBeHidden()

  await button.focus()
  await page.keyboard.press("Enter")
  await expect.poll(() => widthOf(rail(page))).toBe(48)
  expect((await boxOf(button)).x).toBe(52)
  await expect(button).toBeFocused()
  await expect(button).toHaveAttribute("aria-expanded", "false")
  expect(await audit(page)).toEqual([])
  await project.click()
  await expect(
    page.getByRole("menuitem", { name: en["topBar.projectHome"] })
  ).toBeVisible()
  await page.keyboard.press("Escape")

  await page.keyboard.press("Control+b")
  await expect.poll(() => widthOf(rail(page))).toBe(200)

  await runFromPalette(page, en["action.view.railHidden"])
  await expect(rail(page)).toBeHidden()
  await expect(topBar(page).getByText(en["topBar.noProject"])).toBeVisible()
  await page.keyboard.press("Control+b")
  await expect(rail(page)).toBeVisible()
})

for (const { width, closed } of [
  { width: 1000, closed: 48 },
  { width: 480, closed: null },
]) {
  test(`without room for names, the sidebar opens over the workspace at ${width}`, async ({
    page,
    open,
  }) => {
    await page.setViewportSize({ width, height: 700 })
    await open()
    const workspace = await boxOf(page.getByRole("main"))
    await page.keyboard.press("Control+b")
    await expect.poll(() => widthOf(rail(page))).toBe(200)
    expect(await boxOf(page.getByRole("main"))).toEqual(workspace)
    expect(await measure(page)).toEqual([])
    expect(await audit(page)).toEqual([])
    await page.keyboard.press("Escape")
    if (closed) await expect.poll(() => widthOf(rail(page))).toBe(closed)
    else await expect(rail(page)).toBeHidden()
  })
}

test("the side panel follows the window width", async ({ page, open }) => {
  await page.setViewportSize({ width: 1920, height: 900 })
  await open()
  await page.keyboard.press("Control+j")
  await expect(panel(page)).toBeVisible()
  await expect.poll(() => widthOf(panel(page))).toBeCloseTo(360, 0)
  expect(await audit(page)).toEqual([])

  const divider = page.getByRole("separator", { name: en["panel.divider"] })
  const drag = async (to: number) => {
    const { x, y } = await boxOf(divider)
    await page.mouse.move(x, y + 300)
    await page.mouse.down()
    await page.mouse.move(to, y + 300, { steps: 5 })
    await page.mouse.up()
  }
  await drag(300)
  await expect.poll(() => widthOf(panel(page))).toBeCloseTo(640, 0)
  await drag(1900)
  await expect.poll(() => widthOf(panel(page))).toBeCloseTo(280, 0)

  await page.setViewportSize({ width: 1440, height: 900 })
  await expect.poll(() => widthOf(panel(page))).toBeCloseTo(320, 0)

  const workspaceWidth = async () => (await boxOf(page.getByRole("main"))).width
  await page.setViewportSize({ width: 1199, height: 900 })
  await expect(page.getByTestId("panel-overlay")).toBeVisible()
  const covered = await workspaceWidth()
  await page.keyboard.press("Control+j")
  await expect(panel(page)).toBeHidden()
  expect(await workspaceWidth()).toBe(covered)
})

test("the rail loses its labels below 1050", async ({ page, open }) => {
  await page.setViewportSize({ width: 1050, height: 900 })
  await open()
  await expect.poll(() => widthOf(rail(page))).toBe(200)
  await page.setViewportSize({ width: 1049, height: 900 })
  await expect.poll(() => widthOf(rail(page))).toBe(48)
})

test("the palette explains what cannot run", async ({ page, open }) => {
  await open()
  await page.keyboard.press("Control+k")
  await page.getByPlaceholder(en["palette.placeholder"]).fill("start proxy")
  await expect(palette(page).getByRole("status")).not.toHaveText(
    en["palette.hint"]
  )
  expect(await audit(page)).toEqual([])
  await page.keyboard.press("Enter")
  await expect(palette(page)).toBeVisible()
  await page.keyboard.press("Escape")
  await expect(palette(page)).toBeHidden()
})

test("shortcuts open areas, and typing keeps its keys", async ({
  page,
  open,
}) => {
  await open()
  await page.keyboard.press("Control+2")
  await expect(tabs(page).filter({ hasText: "Replay" })).toHaveAttribute(
    "aria-selected",
    "true"
  )
  await page.keyboard.press("Control+w")
  await expect(tabs(page).filter({ hasText: "Replay" })).toHaveCount(0)
  await page.keyboard.press("Control+,")
  const search = page.getByPlaceholder(en["settings.search"])
  await search.fill("a/b")
  await expect(search).toHaveValue("a/b")
})

test("the stop shortcut never pretends to work", async ({ page, open }) => {
  await open()
  const stop = page.getByRole("button", { name: en["action.scope.stopAll"] })
  await expect(stop).toHaveAttribute("aria-disabled", "true")
  // Windows keeps Ctrl+Shift+Esc for the Task Manager, so the app uses another key there.
  const key = process.platform === "win32" ? "Backspace" : "Escape"
  await page.keyboard.press(`ControlOrMeta+Shift+${key}`)
  await expect(page.locator("[data-sonner-toast]")).toContainText(
    en["action.scope.stopAll"]
  )
})

test("tabs move with the keyboard and by dragging", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open()
  await page.keyboard.press("Control+2")
  await page.keyboard.press("Control+3")
  await expect(tabs(page)).toHaveCount(3)
  await tabs(page).nth(2).focus()
  await page.keyboard.press("Home")
  await expect(tabs(page).nth(0)).toBeFocused()
  await page.keyboard.press("Enter")
  await expect(tabs(page).nth(0)).toHaveAttribute("aria-selected", "true")

  const main = await boxOf(page.getByRole("main"))
  const from = await boxOf(tabs(page).nth(0))
  await page.mouse.move(from.x + 20, from.y + 10)
  await page.mouse.down()
  await page.mouse.move(main.x + main.width - 200, main.y + 300, { steps: 5 })
  await page.mouse.move(main.x + main.width - 40, main.y + 400, { steps: 5 })
  await expect(page.getByText(en["workspace.dropHere"])).toBeVisible()
  await page.mouse.up()
  const strips = page.getByRole("tablist", { name: en["workspace.tabs"] })
  await expect(strips).toHaveCount(2)
  await expect(strips.nth(1)).toContainText("Traffic")
  expect(await measure(page)).toEqual([])
  expect(await audit(page)).toEqual([])
})

test("settings change the look at once", async ({ page, open }) => {
  await open()
  await page.keyboard.press("Control+,")
  const html = page.locator("html")
  await page.getByRole("radio", { name: "Light" }).click()
  await expect(html).not.toHaveClass(/dark/)
  await page.getByRole("radio", { name: "Comfortable" }).click()
  await expect(html).toHaveAttribute("data-density", "comfortable")
  expect(await measure(page)).toEqual([])
  expect(await audit(page)).toEqual([])
})

test("a shortcut conflict is refused with its reason", async ({
  page,
  open,
}) => {
  await open()
  await page.keyboard.press("Control+,")
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click()
  const record = (action: string) =>
    page.getByRole("button", { name: new RegExp(`^Change .*${action}`) })
  await record(en["action.go.replay"]).click()
  await page.keyboard.press("Control+1")
  await expect(page.getByRole("alert")).toContainText(en["action.go.traffic"])
  expect(await audit(page)).toEqual([])
})

test("dropped files and links do not leave the page", async ({
  page,
  open,
}) => {
  await open()
  const isPrevented = await page.evaluate(() => {
    const drop = new DragEvent("drop", { bubbles: true, cancelable: true })
    document.body.dispatchEvent(drop)
    return drop.defaultPrevented
  })
  expect(isPrevented).toBe(true)
})
