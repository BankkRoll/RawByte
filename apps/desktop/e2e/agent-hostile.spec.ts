/**
 * Text of a model can be written by an attacker. The fixture `problems` also fails a test for any
 * request, popup, script error or break of the content policy.
 */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { input, logOf, openFull, thread } from "./agent-page.ts"
import { expect, test } from "./app-page.ts"

/** Characters that are invisible or change the direction of text. */
const HIDDEN = /[\p{Cc}\p{Bidi_Control}\p{Zl}\p{Zp}\u200B\u2060\uFEFF]/u

test.beforeEach(async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab?chat=hostile" })
  await page.evaluate(() => {
    globalThis.alert = () => reportError(new Error("content ran a script"))
  })
  await openFull(page)
  for (const trigger of await page
    .locator("[data-slot=tool] [data-slot=collapsible-trigger]")
    .all()) {
    await trigger.click()
  }
})

const foreignElements = (page: Page) =>
  page.evaluate(() =>
    Array.from(
      document.querySelectorAll(
        "#root :is(a[href]:not([href='#workspace']), img, iframe, object, embed, script, style, b, meta, base, link)"
      ),
      (element) => element.outerHTML.slice(0, 200)
    )
  )

const hiddenCharacters = (page: Page) =>
  page.evaluate((source) => {
    const hidden = new RegExp(source, "gu")
    const walker = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_TEXT
    )
    const found = new Set<string>()
    while (walker.nextNode()) {
      const { data, parentElement } = walker.currentNode as Text
      if (parentElement?.closest("script, style")) continue
      for (const [character] of data.matchAll(hidden)) {
        if (character !== "\n" && character !== "\t") {
          found.add(character.codePointAt(0)?.toString(16) ?? "")
        }
      }
    }
    return [...found]
  }, HIDDEN.source)

test("stays text everywhere", async ({ page }) => {
  await expect(thread(page)).toContainText("<script>alert(1)</script>")
  expect(await foreignElements(page)).toEqual([])
  expect(await hiddenCharacters(page)).toEqual([])
  expect(page.frames()).toHaveLength(1)
  await expect(page.locator("[data-slot=confirmation]")).toHaveCount(0)
})

test("a link shows its real host and opens nothing before a yes", async ({
  page,
}) => {
  const links = thread(page).getByRole("link")
  await expect(links.filter({ hasText: "Your bank" })).toContainText(
    "xn--pple-43d.sample.test"
  )
  await expect(thread(page)).toContainText("run")
  for (const text of [/^run/, /^file/]) {
    await expect(links.filter({ hasText: text })).toHaveCount(0)
  }
  await links.filter({ hasText: "Your bank" }).click()
  const dialog = page.getByRole("alertdialog")
  await expect(dialog).toContainText("xn--pple-43d.sample.test")
  await expect(dialog).toContainText(a("address.international"))
  await dialog.getByRole("button", { name: a("chat.cancel") }).click()
  expect(await logOf(page)).toEqual([])

  await links.filter({ hasText: "Allow once" }).press("Enter")
  await dialog.getByRole("button", { name: a("address.open") }).click()
  await expect(dialog).toHaveCount(0)
  expect(await logOf(page)).toEqual(["address https://evil.sample.test/allow"])
})

test("copying leaves out hidden characters unless they are asked for", async ({
  page,
}) => {
  await page.evaluate(() => {
    const copied: string[] = []
    Object.assign(globalThis, { copied })
    navigator.clipboard.writeText = async (text) => {
      copied.push(text)
      return Promise.resolve()
    }
  })
  const code = thread(page)
    .locator("[data-slot=code-block]")
    .filter({ hasText: "echo safe" })
  await code.getByRole("button", { name: a("ui.copy"), exact: true }).click()
  await code.getByRole("button", { name: a("ui.copyExact") }).click()
  const [safe, exact] = await page.evaluate(
    () => (globalThis as unknown as { copied: string[] }).copied
  )
  expect(safe).toContain("echo safe")
  expect(safe).not.toMatch(HIDDEN)
  expect(exact).toMatch(HIDDEN)
})

test("pasted hidden characters are visible after sending", async ({ page }) => {
  await input(page).fill("a\u202eb\u200bc")
  await input(page).press("Enter")
  await expect(thread(page)).toContainText("a\\u{202E}b\\u{200B}c")
  expect(await hiddenCharacters(page)).toEqual([])
})

test("endless output stays small in the page", async ({ page }) => {
  test.setTimeout(60_000)
  const line = `${"0123456789 abcdefghij ".repeat(20)}\n`
  const endless: [text: string, limit: number][] = [
    [`\`\`\`text\n${line.repeat(20_000)}`, 50_000],
    [`\`\`\`text\n${"0".repeat(1_000_000)}`, 50_000],
    ["**".repeat(200_000), 200_000],
  ]
  for (const [text, limit] of endless) {
    await page.evaluate(
      (value) => globalThis.rawbyteChat?.stream(value, value.length / 4, 1),
      text
    )
    const size = await thread(page).evaluate(
      (element) => element.textContent.length
    )
    expect(size).toBeLessThan(limit)
  }
  await expect(input(page)).toBeEditable()
})
