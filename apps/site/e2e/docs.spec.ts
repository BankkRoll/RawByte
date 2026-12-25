import { AxeBuilder } from "@axe-core/playwright"
import { expect, test, type Page } from "@playwright/test"

const TRAFFIC = "docs/workbench/traffic/"
const VERIFY = "docs/start/verify-a-download/"
const FIELDS = "docs/reference/query-fields/"
const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1440, height: 900 }
/** The most that one page may load, compressed, as the site promises to stay light. */
const MOST_SCRIPT = 30_000

const sidebar = (page: Page) => page.locator(".sidebar")
async function expectNoViolations(page: Page): Promise<void> {
  const { violations } = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze()
  expect(violations).toEqual([])
}

test.describe("the sidebar", () => {
  test.use({ viewport: DESKTOP })

  test("fits every section without scrolling and shows no bar", async ({
    page,
  }) => {
    for (const path of [
      "docs/",
      "docs/start/first-test/",
      TRAFFIC,
      "docs/workbench/scripts/",
      FIELDS,
    ]) {
      await page.goto(path)
      const [extra, bar] = await sidebar(page).evaluate((element) => [
        element.scrollHeight - element.clientHeight,
        element.getBoundingClientRect().width - element.clientWidth,
      ])
      expect(extra, path).toBeLessThanOrEqual(0)
      // One pixel is the line beside it.
      expect(bar, path).toBeLessThanOrEqual(1)
    }
  })

  test("opens only the section of the page and keeps what was opened", async ({
    page,
  }) => {
    await page.goto(TRAFFIC)
    const open = sidebar(page).locator("details[open]")
    await expect(open).toHaveCount(2)
    await sidebar(page).getByText("Guides", { exact: true }).click()
    await expect(open).toHaveCount(3)
    await sidebar(page).getByRole("link", { name: "Scan in CI" }).click()
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(
      "Scan in CI"
    )
    await page.goBack()
    await expect(
      sidebar(page).getByRole("link", { name: "Scan in CI" })
    ).toBeVisible()
  })

  test("is used with the arrow keys", async ({ page }) => {
    await page.goto(TRAFFIC)
    const current = sidebar(page).locator("[aria-current]")
    await current.focus()
    await page.keyboard.press("ArrowLeft")
    const group = sidebar(page).locator("summary", { hasText: "Record" })
    await expect(group).toBeFocused()
    await page.keyboard.press("ArrowLeft")
    await expect(current).toBeHidden()
    await page.keyboard.press("ArrowRight")
    await page.keyboard.press("ArrowDown")
    await expect(current).toBeFocused()
    await page.keyboard.press("Home")
    await expect(
      sidebar(page).getByRole("link", { name: "Overview" })
    ).toBeFocused()
    await page.keyboard.press("End")
    await expect(
      sidebar(page).locator("summary", { hasText: "Project" }).last()
    ).toBeFocused()
  })

  test("shows a soft edge and the open page in a low window", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 320 })
    await page.goto("docs/project/faq/")
    await expect(sidebar(page).locator("[aria-current]")).toBeInViewport({
      ratio: 1,
    })
    await expect(sidebar(page)).toHaveAttribute("data-more-above", "")
    const before = await sidebar(page).evaluate(({ scrollTop }) => scrollTop)
    await page.reload()
    expect(await sidebar(page).evaluate(({ scrollTop }) => scrollTop)).toBe(
      before
    )
  })
})

test.describe("the panel on a small screen", () => {
  test.use({ viewport: PHONE })

  test("takes the focus, holds it and gives it back", async ({ page }) => {
    await page.goto(TRAFFIC)
    const button = page.getByRole("button", { name: "All pages" })
    await button.click()
    await expect(sidebar(page).locator("[aria-current]")).toBeFocused()
    await expect(page.locator("main")).toHaveAttribute("inert", "")
    await expectNoViolations(page)
    await page.keyboard.press("Escape")
    await expect(sidebar(page)).toBeHidden()
    await expect(button).toBeFocused()
    await expect(page.locator("main")).not.toHaveAttribute("inert")
  })

  test("closes from its button and from outside", async ({ page }) => {
    await page.goto(TRAFFIC)
    const button = page.getByRole("button", { name: "All pages" })
    await button.click()
    await page.getByRole("button", { name: "Close the list of pages" }).click()
    await expect(sidebar(page)).toBeHidden()
    await button.click()
    await page.mouse.click(PHONE.width - 4, PHONE.height / 2)
    await expect(sidebar(page)).toBeHidden()
  })

  test("leads to the search", async ({ page }) => {
    await page.goto(TRAFFIC)
    await page.getByRole("button", { name: "All pages" }).click()
    await sidebar(page).getByRole("button", { name: "Search" }).click()
    await expect(page.getByRole("combobox")).toBeFocused()
    await page.keyboard.type("callbacks")
    await expect(page.getByRole("option").first()).toBeVisible()
  })

  test("has the headings of the page in a second one", async ({ page }) => {
    await page.goto(TRAFFIC)
    await page.getByRole("button", { name: "On this page" }).click()
    const contents = page.locator(".contents")
    await contents.getByRole("link", { name: "Export" }).click()
    await expect(contents).toBeHidden()
    await expect(page.locator("#export")).toBeInViewport()
  })
})

test("pictures are only shown and never lead anywhere", async ({ page }) => {
  for (const path of ["", "docs/", TRAFFIC]) {
    await page.goto(path)
    await expect(page.locator("figure img:visible").first()).toBeAttached()
    await expect(
      page.locator("a img, button img, [role=button] img, [tabindex='0'] img")
    ).toHaveCount(0)
    const address = page.url()
    await page.locator("figure img:visible").first().click()
    expect(page.url()).toBe(address)
    await expect(page.locator("dialog[open]")).toHaveCount(0)
  }
})

test("a system is chosen once for every page", async ({ page }) => {
  await page.goto(VERIFY)
  const tab = (name: string) => page.getByRole("tab", { name })
  await tab("Windows").click()
  await page.keyboard.press("ArrowRight")
  await expect(tab("macOS")).toBeFocused()
  await expect(page.getByText("shasum")).toBeVisible()
  await expect(page.getByText("Get-FileHash")).toBeHidden()
  await page.goto("docs/")
  await page.goto(VERIFY)
  await expect(tab("macOS")).toHaveAttribute("aria-selected", "true")
  await expect(page.getByRole("tabpanel")).toHaveCount(1)
})

test("long tables can be filtered and become rows on a phone", async ({
  page,
}) => {
  await page.setViewportSize(DESKTOP)
  await page.goto(FIELDS)
  const rows = page.locator(".filter tbody tr:visible")
  await expect(rows).toHaveCount(50)
  const field = page.getByRole("textbox", { name: "Filter fields" })
  await field.fill("response size")
  await expect(rows.first()).toContainText("size")
  expect(await rows.count()).toBeLessThan(10)
  await expect(page.locator(".filter section:visible h3")).not.toHaveCount(8)
  await field.press("Escape")
  await expect(rows).toHaveCount(50)

  await page.locator("#row-status").scrollIntoViewIfNeeded()
  await expect(page.locator(".filter-bar")).toBeInViewport({ ratio: 1 })

  await page.setViewportSize(PHONE)
  const cell = page.locator("#row-host td").nth(2)
  await expect(cell).toHaveCSS("display", "grid")
  await expect(page.getByRole("table").first()).toBeVisible()
  await expect(
    page.locator("#row-host").getByRole("cell").first()
  ).toBeVisible()
})

test("the keys are listed and can be switched off", async ({ page }) => {
  await page.goto(VERIFY)
  await page.keyboard.press("?")
  const dialog = page.getByRole("dialog", { name: "Keyboard" })
  await expect(dialog).toBeVisible()
  await expectNoViolations(page)
  await page.keyboard.press("Escape")
  await page.keyboard.press("n")
  await expect(page).not.toHaveURL(new RegExp(VERIFY))
  await page.keyboard.press("p")
  await expect(page).toHaveURL(new RegExp(VERIFY))

  await page.getByRole("button", { name: "Keyboard" }).click()
  await dialog.getByRole("checkbox").uncheck()
  await dialog.getByRole("button", { name: "Close" }).click()
  await page.keyboard.press("n")
  await page.keyboard.press("/")
  await expect(page.getByRole("combobox")).toBeHidden()
  await expect(page).toHaveURL(new RegExp(VERIFY))
  await page.keyboard.press("Control+k")
  await expect(page.getByRole("combobox")).toBeFocused()
})

test("a page and a heading can be copied", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
  const read = () => page.evaluate(() => navigator.clipboard.readText())
  await page.goto(TRAFFIC)
  await page.getByRole("button", { name: "Copy page" }).click()
  await expect(page.getByText("Copied")).toBeVisible()
  expect(await read()).toMatch(/^# Traffic\r?\n/)
  await page.getByRole("link", { name: "Link to: Export" }).click()
  await expect.poll(read).toMatch(/\/docs\/workbench\/traffic\/#export$/)
})

test("nothing moves while a page loads, and the script is small", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const target = window as unknown as { shift: number }
    target.shift = 0
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        target.shift += (entry as unknown as { value: number }).value
      }
    }).observe({ type: "layout-shift", buffered: true })
  })
  for (const size of [DESKTOP, PHONE]) {
    await page.setViewportSize(size)
    for (const path of ["", "docs/", TRAFFIC, VERIFY, FIELDS]) {
      await page.goto(path)
      await page.waitForLoadState("networkidle")
      const shift = await page.evaluate(
        () => (window as unknown as { shift: number }).shift
      )
      expect(shift, `${path} at ${size.width}`).toBeLessThan(0.001)
    }
  }
  const script = await page.locator('script[type="module"]').getAttribute("src")
  const file = await page.request.get(script ?? "")
  const { gzipSync } = await import("node:zlib")
  expect(gzipSync(await file.body()).length).toBeLessThan(MOST_SCRIPT)
})
