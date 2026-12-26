import { AxeBuilder } from "@axe-core/playwright"
import { expect, test, type Locator, type Page } from "@playwright/test"

import { NOTICE } from "../site.config.ts"

const TRAFFIC = "docs/workbench/traffic/"
const FIELDS = "docs/reference/query-fields/"
/** One page of each kind. */
const KINDS = ["", "docs/", TRAFFIC, "privacy/", "terms/", "404.html"]
const PHONE = { width: 360, height: 780 }
const TABLET = { width: 1024, height: 800 }
const DESKTOP = { width: 1440, height: 900 }

test.skip(NOTICE === null, "The site has no notice.")

const noticeOf = (page: Page) =>
  page.getByRole("complementary", { name: "Project status" })

async function boxOf(locator: Locator) {
  const box = await locator.boundingBox()
  if (!box) throw new Error("the element is not visible")
  return { ...box, bottom: box.y + box.height }
}

/** Clicks where a person would. The click of a locator may scroll the page first. */
async function clickInPlace(page: Page, target: Locator): Promise<void> {
  const { x, y, width, height } = await boxOf(target)
  await page.mouse.click(x + width / 2, y + height / 2)
}

/** Scrolls and waits until the styles know how much of the notice is left. */
async function scrollPage(page: Page, top: number): Promise<void> {
  await page.evaluate(
    (y) =>
      new Promise<void>((resolve) => {
        window.scrollTo({ top: y, behavior: "instant" })
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()))
      }),
    top
  )
}

for (const theme of ["dark", "light"]) {
  for (const size of [PHONE, DESKTOP]) {
    test(`it stands above the header and scrolls away, ${theme} at ${size.width}`, async ({
      page,
    }) => {
      await page.addInitScript(
        (choice) => localStorage.setItem("theme", choice),
        theme
      )
      await page.setViewportSize(size)
      for (const path of KINDS) {
        await page.goto(path)
        const notice = noticeOf(page)
        const header = page.locator(".header")
        await expect(notice).toHaveCount(1)
        await expect(notice).toHaveText(NOTICE ?? "")
        await expect(notice.locator("svg")).toBeVisible()

        const before = await boxOf(notice)
        expect(before.y).toBe(0)
        expect(before.width).toBe((await boxOf(page.locator("body"))).width)
        expect((await boxOf(header)).y).toBeCloseTo(before.bottom, 0)
        if (size === DESKTOP) expect(before.height).toBeLessThan(40)
        const extra = await page.evaluate(
          () => document.documentElement.scrollWidth - innerWidth
        )
        expect(extra, path).toBeLessThanOrEqual(0)
        const { violations } = await new AxeBuilder({ page })
          .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
          .analyze()
        expect(violations, path).toEqual([])

        await page.evaluate(() => {
          document.body.style.paddingBottom = "2000px"
        })
        await scrollPage(page, 600)
        await expect(notice).not.toBeInViewport()
        // On a page that is short, the frame ends before the header could stay.
        if (path !== "404.html") expect((await boxOf(header)).y).toBe(0)
      }
    })
  }
}

test("the skip link stays first and is not covered", async ({ page }) => {
  await page.setViewportSize(PHONE)
  await page.goto(TRAFFIC)
  await page.keyboard.press("Tab")
  const skip = page.getByRole("link", { name: "Skip to content" })
  await expect(skip).toBeFocused()
  const isOnTop = await skip.evaluate((link) => {
    const { left, top, width, height } = link.getBoundingClientRect()
    return (
      document.elementFromPoint(left + width / 2, top + height / 2) === link
    )
  })
  expect(isOnTop).toBe(true)
  await page.keyboard.press("Enter")
  await expect(page.locator("main")).toBeFocused()
})

test("the lists beside a page end with the window", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 500 })
  await page.goto(FIELDS)
  for (const top of [0, 10, 600]) {
    await scrollPage(page, top)
    const header = await boxOf(page.locator(".header"))
    const sidebar = await boxOf(page.locator(".sidebar"))
    expect(sidebar.y).toBeCloseTo(header.bottom, 0)
    expect(sidebar.bottom).toBeCloseTo(500, 0)
    const contents = await boxOf(page.locator(".contents"))
    expect(contents.y).toBeCloseTo(header.bottom, 0)
    expect(contents.bottom).toBeLessThanOrEqual(501)
  }
})

for (const size of [PHONE, TABLET]) {
  test(`the panels open in the right place at ${size.width}`, async ({
    page,
  }) => {
    await page.setViewportSize(size)
    await page.goto(TRAFFIC)
    for (const top of [0, 12, 900]) {
      await scrollPage(page, top)
      const bar = page.locator(".docs-bar")
      await clickInPlace(
        page,
        page.getByRole("button", { name: "On this page" })
      )
      const contents = page.locator(".contents")
      const box = await boxOf(contents)
      expect(Math.abs(box.y - (await boxOf(bar)).bottom)).toBeLessThan(2)
      expect(box.bottom).toBeLessThanOrEqual(size.height)
      await page.keyboard.press("Escape")
      await expect(contents).toBeHidden()

      const button = page.getByRole("button", { name: "All pages" })
      if (size !== PHONE) {
        // The sidebar stands beside the page, so nothing has to open it.
        await expect(button).toBeHidden()
        continue
      }
      await clickInPlace(page, button)
      const panel = await boxOf(page.locator(".sidebar"))
      expect([panel.y, panel.height]).toEqual([0, size.height])
      await expect(page.locator(".notice")).toHaveAttribute("inert", "")
      await page.keyboard.press("Escape")
      await expect(button).toBeFocused()
      await expect(page.locator(".notice")).not.toHaveAttribute("inert")
      expect(await page.evaluate(() => scrollY)).toBe(top)
    }
  })
}

test("headings and table heads stay below the bars", async ({ page }) => {
  for (const size of [PHONE, TABLET, DESKTOP]) {
    await page.setViewportSize(size)
    await page.goto(FIELDS)
    const ids = await page
      .locator("main :is(h2, h3)[id]")
      .evaluateAll((headings) => headings.map(({ id }) => id))
    expect(ids.length).toBeGreaterThan(2)
    for (const id of [ids[0], ids[2]]) {
      await page.goto("about:blank")
      await page.goto(`${FIELDS}#${id}`)
      const bars = await page
        .locator(".header, .docs-bar")
        .evaluateAll((elements) =>
          Math.max(...elements.map((e) => e.getBoundingClientRect().bottom))
        )
      const heading = await boxOf(page.locator(`[id="${id}"]`))
      expect(heading.y, `${id} at ${size.width}`).toBeGreaterThanOrEqual(bars)
      expect(heading.bottom).toBeLessThan(size.height)
    }
  }

  const head = page.locator("main thead").first()
  const table = page.locator("main table").first()
  await table.locator("tbody tr").nth(3).scrollIntoViewIfNeeded()
  const middle = await table.evaluate(
    (element) => element.getBoundingClientRect().top + scrollY + 60
  )
  await scrollPage(page, middle)
  const header = await boxOf(page.locator(".header"))
  const cell = await boxOf(head.locator("th").first())
  expect(cell.y).toBeGreaterThanOrEqual(header.bottom - 1)
})

test("it needs no script", async ({ browser }) => {
  const context = await browser.newContext({
    javaScriptEnabled: false,
    viewport: PHONE,
  })
  const page = await context.newPage()
  for (const path of KINDS) {
    await page.goto(path)
    await expect(noticeOf(page)).toBeVisible()
  }
  await context.close()
})
