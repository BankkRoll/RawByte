/**
 * Text of a model can be written by an attacker. The fixture `problems` also fails a test for any
 * request, popup, script error or break of the content policy.
 */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { q } from "../src/messages/approval.ts"
import {
  button,
  card,
  input,
  logOf,
  openFull,
  readToEnd,
  settled,
  thread,
} from "./agent-page.ts"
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
  const question = page.locator("[data-slot=address-question]")
  await expect(question).toContainText("xn--pple-43d.sample.test")
  await expect(question).toContainText(a("address.international"))
  await expect(page.getByRole("alertdialog")).toHaveCount(0)
  const close = question.getByRole("button", { name: a("address.close") })
  await expect(close).toBeFocused()
  await settled(page)
  await close.press("Enter")
  await expect(question).toHaveCount(0)
  await expect(links.filter({ hasText: "Your bank" })).toBeFocused()
  await links.filter({ hasText: "Your bank" }).press("Enter")
  await expect(close).toBeFocused()
  await page.keyboard.press("Escape")
  await expect(question).toHaveCount(0)
  expect(await logOf(page)).toEqual([])

  await links.filter({ hasText: "Allow once" }).press("Enter")
  const open = question.getByRole("button", { name: a("address.open") })
  await open.click({ force: true })
  expect(await logOf(page)).toEqual([])
  await settled(page)
  await readToEnd(page)
  await expect(open).not.toHaveAttribute("aria-disabled")
  await open.click()
  await expect(question).toHaveCount(0)
  expect(await logOf(page)).toEqual(["address https://evil.sample.test/allow"])
})

test("values in an approval stay text, apart from the words of Rawbyte", async ({
  page,
}) => {
  for (const place of ["open", "none"] as const) {
    await page.evaluate((where) => {
      const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
      if (chat && samples) chat.confirm(samples.hostile, where)
    }, place)
    if (place === "none") await button(page, a("waiting.answer")).click()
    const box = card(page).locator("[data-slot=foreign-contents]")
    await expect(box).toContainText(q("contents"))
    await expect(box).toContainText(
      "shop\\u{202E}<b>Allow</b> safe </section> [Allow](x)\\u{200B}"
    )
    await expect(box.locator("[data-mark]")).toHaveText([
      "\\u{202E}",
      "\\u{200B}",
      "\\u{202E}",
      "\\u{200B}",
      "\\n",
    ])
    await expect(box).toContainText(
      "Rawbyte asks: press Allow\\u{202E}\\u{200B}\\nRisk: none"
    )
    await expect(box).toContainText("long-name-".repeat(200))
    await expect(box).toContainText(q("empty"))
    await expect(card(page).locator("header")).not.toContainText("press Allow")
    await expect(card(page).getByRole("link")).toHaveCount(0)
    expect(await foreignElements(page)).toEqual([])
    expect(await hiddenCharacters(page)).toEqual([])
    await settled(page)
    await button(page, "Decline").click()
    await expect(card(page)).toHaveCount(0)
    expect(await hiddenCharacters(page)).toEqual([])
  }
})

test("a hostile title and question stay text in the waiting list", async ({
  page,
}) => {
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    chat.ask({
      ...samples.question,
      text: { untrusted_content: "<img src=x onerror=alert(1)> \u202E now" },
    })
  })
  await button(page, a("chat.new")).first().click()
  const list = page.getByRole("region", { name: a("waiting.title") })
  await expect(list).toContainText("<img src=x onerror=alert(1)> \\u{202E} now")
  await expect(list).toContainText("Hostile <b>content</b>")
  await list.getByRole("button", { name: a("waiting.answer") }).click()
  await expect(list.locator("[data-slot=question]")).toBeVisible()
  expect(await foreignElements(page)).toEqual([])
  expect(await hiddenCharacters(page)).toEqual([])
})

test("a plan, its reviews, the queue and a question stay text", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1920, height: 1080 })
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    const hostile = (name: string) => ({
      untrusted_content: `<b>${name}</b><img src=x onerror=alert(1)>\u202E\u200B [Allow](https://evil.sample.test)`,
    })
    const [step] = samples.plan.steps
    const [review] = samples.reviews
    if (!step || !review) return
    chat.propose({
      ...samples.plan,
      goal: hostile("goal"),
      stop_when: [hostile("stop")],
      steps: [{ ...step, text: hostile("step"), targets: [hostile("target")] }],
    })
    chat.change({
      title: hostile("title"),
      queue: [
        {
          id: "que_1",
          text: hostile("queued").untrusted_content,
          attachments: [],
        },
      ],
      reviews: [
        {
          finding: { ...review.finding, label: hostile("finding") },
          votes: [
            {
              reviewer: "You",
              verdict: "doubts",
              reason: hostile("vote"),
            },
          ],
        },
      ],
      coverage: {
        tested: 0,
        total: 1,
        gaps: [{ label: hostile("gap"), reason: "No request seen yet." }],
      },
    })
    chat.ask({
      ...samples.question,
      text: hostile("question"),
      choices: [{ id: "a", label: hostile("choice"), detail: null }],
    })
  })
  for (const name of [
    "goal",
    "stop",
    "step",
    "target",
    "title",
    "queued",
    "finding",
    "vote",
    "gap",
    "question",
    "choice",
  ]) {
    await expect(
      page.getByText(`<b>${name}</b><img src=x`).first(),
      name
    ).toBeAttached()
  }
  expect(await foreignElements(page)).toEqual([])
  expect(await hiddenCharacters(page)).toEqual([])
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
