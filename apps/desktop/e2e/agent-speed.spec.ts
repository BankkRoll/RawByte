/**
 * Long conversations and fast answers must stay smooth, and text must not move while it is read.
 *
 * The budgets are generous, because other tests run at the same time. They still catch what really
 * goes wrong: drawing every message, or work that grows with the length of an answer.
 */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { openFull, thread } from "./agent-page.ts"
import { expect, test } from "./app-page.ts"

/** Longest 95th percentile between two frames, in milliseconds. */
const FRAME_BUDGET = 50
const PARAGRAPH =
  "The **server** checked the `session` of the reader and returned the order.\n\n- one\n- two\n\n"

const report = (type: string, result: unknown) =>
  test.info().annotations.push({ type, description: JSON.stringify(result) })

/** Runs something and measures every frame until it is over. */
const frames = (page: Page, kind: "scroll" | "stream", text: string) =>
  thread(page).evaluate(
    async (element, [what, answer]) => {
      const frame = () =>
        new Promise<number>((resolve) => requestAnimationFrame(resolve))
      const times: number[] = []
      let mostItems = 0
      let last = await frame()
      const isWorking = () => element.querySelector("[aria-busy=true]") !== null
      const count = async () => {
        const now = await frame()
        times.push(now - last)
        last = now
        mostItems = Math.max(
          mostItems,
          element.querySelectorAll("[data-slot=conversation-item]").length
        )
      }
      if (what === "scroll") {
        element.dispatchEvent(new WheelEvent("wheel"))
        for (let step = 0; step < 150; step += 1) {
          element.scrollTop -= step < 100 ? 400 : 20_000
          await count()
        }
      } else {
        void globalThis.rawbyteChat?.stream(answer, 200, 5)
        for (let wait = 0; wait < 60 && !isWorking(); wait += 1) await count()
        while (isWorking()) await count()
      }
      const sorted = times.toSorted((left, right) => left - right)
      return {
        frames: times.length,
        median: sorted[Math.floor(sorted.length / 2)] ?? 0,
        p95: sorted[Math.floor(sorted.length * 0.95)] ?? 0,
        mostItems,
      }
    },
    [kind, text] as const
  )

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
})

test("5,000 messages scroll smoothly", async ({ page, open }) => {
  await open({ hash: "#lab?chat=long" })
  await openFull(page)
  await expect(page.getByText(/^Answer 5000\./)).toBeVisible()
  const result = await frames(page, "scroll", "")
  report("scroll", result)
  expect(result.mostItems).toBeLessThan(60)
  expect(result.p95).toBeLessThan(FRAME_BUDGET)
})

test("a long answer in a long conversation stays smooth", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?chat=long" })
  await openFull(page)
  await expect(page.getByText(/^Answer 5000\./)).toBeVisible()
  const result = await frames(page, "stream", PARAGRAPH.repeat(1_200))
  report("stream", result)
  expect(result.frames).toBeGreaterThan(30)
  expect(result.p95).toBeLessThan(FRAME_BUDGET)
})

test("the end is followed until the reader leaves it, and text never jumps", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openFull(page)
  // Reads what was painted. Between a change and its frame the sizes are not settled yet.
  const gap = () =>
    thread(page).evaluate(
      (element) =>
        new Promise<number>((resolve) =>
          requestAnimationFrame(() =>
            requestAnimationFrame(() => {
              const observer = new ResizeObserver(() => {
                observer.disconnect()
                queueMicrotask(() =>
                  resolve(
                    element.scrollHeight -
                      element.clientHeight -
                      element.scrollTop
                  )
                )
              })
              observer.observe(element)
            })
          )
        )
    )
  const writing = page.evaluate(
    (text) => globalThis.rawbyteChat?.stream(text, 20, 15),
    PARAGRAPH.repeat(60)
  )
  await expect(page.getByText(a("message.waiting"))).toBeVisible()
  for (let check = 0; check < 10; check += 1) {
    await page.waitForTimeout(50)
    expect(await gap()).toBeLessThan(2)
  }

  await thread(page).hover()
  await page.mouse.wheel(0, -500)
  await expect(
    page.getByRole("button", { name: a("ui.jumpToEnd") })
  ).toBeVisible()
  const mark = page.getByText("Before the write test")
  const place = async () => (await mark.boundingBox())?.y
  await page.waitForTimeout(100)
  const before = await place()
  const height = await thread(page).evaluate((element) => element.scrollHeight)
  await page.waitForTimeout(800)
  expect(await place()).toBe(before)
  expect(
    await thread(page).evaluate((element) => element.scrollHeight)
  ).toBeGreaterThan(height)

  await page.getByRole("button", { name: a("ui.jumpToEnd") }).click()
  await writing
  await page.waitForTimeout(100)
  expect(await gap()).toBeLessThan(2)
})

test("a search reaches a message that was never drawn", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?chat=long" })
  await openFull(page)
  await page.getByRole("button", { name: a("chat.find") }).click()
  await page.getByRole("textbox", { name: a("chat.find") }).fill("Answer 1234.")
  await expect(page.getByText(/^Answer 1234\./)).toBeInViewport()
})
