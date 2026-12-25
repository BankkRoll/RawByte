/** A value of 10 MB must not stop the window. */
import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { expect, test } from "./app-page.ts"
import { add, command, d, input, openDecoder, output } from "./decoder-page.ts"

const SIZE = 10_000_000
/** Longest time without a frame, in milliseconds. The other tests run at the same time. */
const LONGEST_PAUSE = 400

/** Measures the longest time between two frames while something happens. */
async function longestPause(page: Page, work: () => Promise<void>) {
  await page.evaluate(() => {
    const state = { last: performance.now(), longest: 0, isOver: false }
    Object.assign(globalThis, { pauses: state })
    const next = () => {
      const now = performance.now()
      state.longest = Math.max(state.longest, now - state.last)
      state.last = now
      if (!state.isOver) requestAnimationFrame(next)
    }
    requestAnimationFrame(next)
  })
  await work()
  return page.evaluate(() => {
    const state = (
      globalThis as unknown as {
        pauses: { longest: number; isOver: boolean }
      }
    ).pauses
    state.isOver = true
    return Math.round(state.longest)
  })
}

test("10 MB of input keep the window usable", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await openDecoder(page)
  const report = (type: string, pause: number) => {
    test.info().annotations.push({ type, description: `${pause} ms` })
    expect(pause, type).toBeLessThan(LONGEST_PAUSE)
  }

  await input(page).focus()
  report(
    "paste",
    await longestPause(page, async () => {
      await page.evaluate((size) => {
        const line = '{"id":1,"name":"some value"}\n'
        const data = new DataTransfer()
        data.setData("text/plain", line.repeat(size / line.length))
        document.activeElement?.dispatchEvent(
          new ClipboardEvent("paste", {
            clipboardData: data,
            bubbles: true,
            cancelable: true,
          })
        )
      }, SIZE)
      await expect(page.getByTestId("decoder-input-size")).toHaveText("10.0 MB")
    })
  )
  report(
    "run",
    await longestPause(page, async () => {
      await add(page, "reverse")
      await expect(output(page)).toContainText("eulav emos", {
        timeout: 30_000,
      })
    })
  )
  report(
    "scroll",
    await longestPause(page, async () => {
      await output(page).evaluate((element) => {
        element.scrollTop = element.scrollHeight
      })
      await page
        .getByRole("button", { name: en["message.nextPart"] })
        .last()
        .click()
      await expect(output(page)).toContainText("eulav emos")
    })
  )
  report(
    "compare",
    await longestPause(page, async () => {
      await command(page, en["action.decoder.compare"]).click()
      const dialog = page.getByRole("dialog")
      await expect(dialog).toContainText("Removed lines", { timeout: 60_000 })
      await dialog.getByRole("tab", { name: d("compare.bytes") }).click()
      await expect(dialog.locator("[data-changed]").first()).toBeVisible({
        timeout: 30_000,
      })
      await page.keyboard.press("Escape")
    })
  )
})
