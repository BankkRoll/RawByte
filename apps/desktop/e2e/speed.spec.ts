/**
 * The table must stay smooth with a million rows.
 *
 * The budget is generous, because the other tests run at the same time. It still catches what really
 * goes wrong: drawing every row, or work that grows with the number of rows.
 */
import type { Page } from "@playwright/test"

import { expect, test } from "./app-page.ts"
import { arrive, grid, rowAt } from "./traffic-page.ts"

/** Longest 95th percentile between two frames, in milliseconds. */
const FRAME_BUDGET = 50

/** Scrolls for a while and measures every frame. */
const scroll = (page: Page, step: number) =>
  grid(page).evaluate(async (element, distance) => {
    const frame = () =>
      new Promise<number>((resolve) => requestAnimationFrame(resolve))
    const times: number[] = []
    let mostRows = 0
    let last = await frame()
    for (let count = 0; count < 180; count += 1) {
      element.scrollTop += distance
      const now = await frame()
      times.push(now - last)
      last = now
      mostRows = Math.max(
        mostRows,
        element.querySelectorAll("[role=row]").length
      )
    }
    const sorted = times.toSorted((left, right) => left - right)
    const at = (share: number) =>
      Math.round((sorted[Math.floor(sorted.length * share)] ?? 0) * 10) / 10
    return {
      median: at(0.5),
      p95: at(0.95),
      worst: at(0.999),
      late: times.filter((time) => time > 25).length,
      mostRows,
    }
  }, step)

/** Keeps the numbers in the report of the run. */
const report = (type: string, result: unknown) =>
  test.info().annotations.push({ type, description: JSON.stringify(result) })

test("a million rows scroll smoothly", async ({ page, open }) => {
  await page.setViewportSize({ width: 1920, height: 1080 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  for (const [name, step] of [
    ["slow", 60],
    ["fast", 400],
    ["jumps", 25_000],
  ] as const) {
    const result = await scroll(page, step)
    report(name, result)
    expect(result.mostRows, name).toBeLessThan(80)
    expect(result.p95, name).toBeLessThan(FRAME_BUDGET)
  }
})

test("live traffic does not slow the table down", async ({ page, open }) => {
  await page.setViewportSize({ width: 1920, height: 1080 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await page.evaluate(() => {
    setInterval(() => globalThis.rawbyteLab?.arrive(20), 50)
  })
  const result = await scroll(page, 0)
  report("live", result)
  expect(result.p95).toBeLessThan(FRAME_BUDGET)
  await arrive(page, 1)
  await expect(grid(page)).not.toHaveAttribute("aria-rowcount", "1000001")
})
