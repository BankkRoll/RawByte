/** Large answers and long histories must not stop the window. */
import { en } from "../src/messages/en.ts"
import { expect, test } from "./app-page.ts"
import {
  command,
  openReplay,
  r,
  rawField,
  requestPane,
  responsePane,
  sendAs,
  showRequestAs,
  stored,
  versionRow,
  writePath,
} from "./replay-page.ts"
import { longestPause } from "./pause.ts"

/** Longest time without a frame, in milliseconds. Generous, because slow computers run this too. */
const LONGEST_PAUSE = 400

const report = (type: string, pause: number) => {
  test.info().annotations.push({ type, description: `${pause} ms` })
  expect(pause, type).toBeLessThan(LONGEST_PAUSE)
}

test("an answer of 10 MB keeps the window usable", async ({ page, open }) => {
  await page.setViewportSize({ width: 1600, height: 1000 })
  await open({ hash: "#lab" })
  await openReplay(page)
  await writePath(page, "/large")
  report(
    "send",
    await longestPause(page, async () => {
      await sendAs(page, 1)
      await expect(responsePane(page)).toContainText("10.5 MB")
      await expect(responsePane(page)).toContainText("00000001")
    })
  )
  await sendAs(page, 2)
  report(
    "compare",
    await longestPause(page, async () => {
      await command(page, en["action.replay.compare"]).click()
      await page
        .getByRole("dialog")
        .getByRole("tab", { name: r("compare.response"), exact: true })
        .click()
      await expect(page.getByRole("dialog").locator("[aria-busy]")).toHaveCount(
        0,
        { timeout: 60_000 }
      )
    })
  )
})

test("a tree of 10,000 versions opens, scrolls and grows", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1600, height: 1000 })
  await open({ hash: "#lab?versions=10000" })
  report(
    "open",
    await longestPause(page, async () => {
      await openReplay(page)
      await expect(versionRow(page, 10_000)).toBeVisible({ timeout: 30_000 })
    })
  )
  expect(await page.getByRole("treeitem").count()).toBeLessThan(60)
  const tree = page.getByRole("tree")
  await tree.focus()
  report(
    "move",
    await longestPause(page, async () => {
      await page.keyboard.press("Home")
      await expect(versionRow(page, 1)).toBeVisible()
      await page.keyboard.press("End")
      await expect(versionRow(page, 1)).toHaveCount(0)
    })
  )
  await showRequestAs(page, "raw")
  await rawField(page).focus()
  report(
    "type",
    await longestPause(page, async () => {
      await page.keyboard.type("0123456789", { delay: 20 })
      await expect.poll(() => stored(page)).toContain("9")
    })
  )
  report(
    "send",
    await longestPause(page, async () => {
      await requestPane(page)
        .getByRole("switch", { name: r("fixes.raw") })
        .click()
      await sendAs(page, 10_001)
      await expect(versionRow(page, 10_001)).toBeVisible()
    })
  )
})
