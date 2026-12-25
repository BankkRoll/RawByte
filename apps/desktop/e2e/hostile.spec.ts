/**
 * Content of targets must stay text in every place that shows it. The fixture `problems` also fails
 * a test for any request, popup, script error or break of the content policy.
 */
import type { Page } from "@playwright/test"

import { en, type MessageKey } from "../src/messages/en.ts"
import { expect, test } from "./app-page.ts"
import { grid, openView, pane, rowAt, rowWith, viewer } from "./traffic-page.ts"

const VIEWS = [
  "message.pretty",
  "message.raw",
  "message.hex",
  "message.tree",
  "message.rendered",
] as const satisfies readonly MessageKey[]

/** Lists every element that content could only have made by being read as HTML. */
const foreignElements = (page: Page) =>
  page.evaluate(() =>
    Array.from(
      document.querySelectorAll(
        "#root :is(a[href]:not([href='#workspace']), img, iframe, object, embed, form, script, style, svg text, b, meta, base, link)"
      ),
      (element) => element.outerHTML.slice(0, 200)
    )
  )

/** Lists characters in the page that are invisible or change the direction of text. */
const hiddenCharacters = (page: Page) =>
  page.evaluate(() => {
    const walker = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_TEXT
    )
    const found = new Set<string>()
    while (walker.nextNode()) {
      const { data, parentElement } = walker.currentNode as Text
      if (parentElement?.closest("script, style")) continue
      for (const [character] of data.matchAll(
        /[\p{Cc}\p{Bidi_Control}\p{Zl}\p{Zp}\u200B-\u200D\u2060\uFEFF]/gu
      )) {
        if (character !== "\n" && character !== "\t") {
          found.add(character.codePointAt(0)?.toString(16) ?? "")
        }
      }
    }
    return [...found]
  })

test("no view turns content into page elements", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await page.evaluate(() => {
    globalThis.alert = () => reportError(new Error("content ran a script"))
  })
  const title = await page.title()
  const response = pane(page, "response")
  for (const part of ["/signin", "xn--pple-43d.test", "/many", "/jp"]) {
    await rowWith(page, part).click()
    for (const view of VIEWS) {
      await openView(response, view)
      await expect(response.getByRole("tabpanel")).toBeVisible()
      await expect(response.locator("[aria-busy=true]")).toHaveCount(0)
      expect.soft(await foreignElements(page), `${part} ${view}`).toEqual([])
      expect.soft(await hiddenCharacters(page), `${part} ${view}`).toEqual([])
    }
  }
  expect(await page.title()).toBe(title)
  expect(page.frames()).toHaveLength(1)
})

test("invisible and direction characters have labels", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  const row = rowWith(page, "xn--pple-43d.test")
  await expect(
    row.getByRole("img", { name: en["traffic.international"] })
  ).toBeVisible()
  await row.click()
  const response = pane(page, "response")
  await openView(response, "message.raw")
  const marks = viewer(response).locator("[data-mark]")
  await expect(marks.filter({ hasText: "\\x1B" }).first()).toBeVisible()
  await expect(marks.filter({ hasText: "\\u{202E}" })).toBeVisible()
  await expect(marks.filter({ hasText: "\\u{200B}" })).toBeVisible()
})

test("content cannot change the direction or leave its row", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await expect(rowWith(page, "/signin")).toBeVisible()
  const styles = await grid(page)
    .locator("[data-slot=untrusted-text]")
    .evaluateAll((elements) =>
      elements.map((element) => getComputedStyle(element).unicodeBidi)
    )
  expect(styles.length).toBeGreaterThan(20)
  expect(new Set(styles)).toEqual(new Set(["isolate-override"]))
  await rowWith(page, "xn--pple-43d.test").click()
  const response = pane(page, "response")
  await openView(response, "message.raw")
  const heights = await viewer(response)
    .locator("[data-row]")
    .evaluateAll((rows) =>
      rows.map((row) => [
        row.getBoundingClientRect().height,
        getComputedStyle(row).overflowY,
      ])
    )
  expect(new Set(heights.map(String))).toEqual(new Set(["20,clip"]))
})

test("a heavy pattern is stopped and the window stays alive", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await page.evaluate(() => {
    const lab = globalThis.rawbyteLab
    if (lab) lab.find = () => new Promise(() => undefined)
  })
  await rowWith(page, "/one-line.txt").click()
  const response = pane(page, "response")
  await page.keyboard.press("Control+f")
  await response.getByRole("button", { name: en["find.regex"] }).click()
  await response.getByRole("textbox").fill("(0+)+$")
  await expect(response).toContainText(en["find.searching"])
  await expect(response).toContainText(en["find.tooLong"], { timeout: 15_000 })
})
