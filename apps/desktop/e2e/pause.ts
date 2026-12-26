/** Measures whether the window keeps drawing. */
import type { Page } from "@playwright/test"

/** Measures the longest time between two frames while something happens. */
export async function longestPause(page: Page, work: () => Promise<void>) {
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
