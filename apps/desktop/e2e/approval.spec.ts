/** Approvals: always inline, read to their end, and never answered by accident. */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { q } from "../src/messages/approval.ts"
import {
  ask,
  button,
  card,
  input,
  logOf,
  openFull,
  readToEnd,
  type Sample,
  settled,
  strike,
  thread,
} from "./agent-page.ts"
import { audit, expect, measure, test } from "./app-page.ts"

const ONCE = "Allow once"
const DECLINE = "Decline"
const CHANGE = "Allow this change"
const KIND = "Allow all of this kind"

const isOff = (page: Page, name: string) =>
  expect(button(page, name)).toHaveAttribute("aria-disabled", "true")
const works = (page: Page, name: string) =>
  expect(button(page, name)).not.toHaveAttribute("aria-disabled")

test.beforeEach(async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await openFull(page)
})

test("refuses a click that comes too early and accepts a deliberate one", async ({
  page,
}) => {
  await ask(page, "replay")
  await expect(card(page)).toBeVisible()
  await strike(page, ONCE)
  expect(await logOf(page)).toEqual([])
  await settled(page)
  await works(page, ONCE)
  await strike(page, ONCE)
  await expect(card(page)).toHaveCount(0)
  expect(await logOf(page)).toEqual(['approval apr_replay {"choice":"once"}'])
})

test("stays in the conversation as one line, with the answer and the time", async ({
  page,
}) => {
  await ask(page, "replay")
  await works(page, ONCE)
  await strike(page, ONCE)
  const line = thread(page)
    .getByRole("paragraph")
    .filter({ hasText: a("decision.allowed_once") })
  await expect(line).toHaveText(
    /^Allowed once \d\d:\d\d: Replay GET \/v1\/orders\/1042 as Buyer B$/
  )
  await expect(line.locator("time")).toHaveAttribute("datetime", /Z$/)
})

test("covers nothing, opens no dialog and leaves the text where it is", async ({
  page,
}) => {
  const box = await thread(page).boundingBox()
  if (!box) throw new Error("There is no conversation.")
  const x = box.x + box.width / 2
  await thread(page).evaluate((area) => {
    area.scrollTop = 300
  })
  for (const place of [0.02, 0.2, 0.45, 0.55, 0.8, 0.98]) {
    const y = box.y + box.height * place
    await page.mouse.move(x, y)
    const text = await textAt(page, x, y)
    const before = await topOf(text)
    await ask(page, "replay")
    await expect(card(page)).toBeVisible()
    // The place is corrected before each frame is painted, so only a settled one can be measured.
    await settled(page)
    const shift = Math.abs((await topOf(text)) - before)
    expect(shift, `pointer at ${place}`).toBeLessThan(1)
    await expect(
      page.getByRole("dialog").or(page.getByRole("alertdialog"))
    ).toHaveCount(0)
    const [question, rest] = await Promise.all([
      card(page).boundingBox(),
      thread(page).boundingBox(),
    ])
    if (!question || !rest) throw new Error("Something is missing.")
    expect(
      question.y + question.height <= rest.y + 1 ||
        question.y >= rest.y + rest.height - 1
    ).toBe(true)
    await strike(page, DECLINE)
    await expect(card(page)).toHaveCount(0)
    await thread(page).evaluate((area) => {
      area.scrollTop = 300
    })
  }
})

/** The text of the conversation under a point. */
const textAt = async (page: Page, x: number, y: number) => {
  const found = await page.evaluateHandle(
    ([left, top]) =>
      document
        .elementsFromPoint(left, top)
        .find((one) => one.closest("article")),
    [x, y] as const
  )
  const element = found.asElement()
  if (!element) throw new Error("There is no text.")
  return element
}
const topOf = (element: Awaited<ReturnType<typeof textAt>>) =>
  element.evaluate((one) => one.getBoundingClientRect().top)

test("the next one does not take the place of the last answer", async ({
  page,
}) => {
  await ask(page, "replay")
  await ask(page, "scope")
  await settled(page)
  await expect(card(page)).toContainText(a("ask.position", { count: 2 }))
  await works(page, ONCE)
  await strike(page, ONCE)
  await expect(card(page)).toContainText("Change the scope")
  await page.mouse.down()
  await page.mouse.up()
  expect(await logOf(page)).toHaveLength(1)
  await expect(card(page)).toBeVisible()
})

test("takes no focus and no key from somebody who is writing", async ({
  page,
}) => {
  await input(page).fill("I am writ")
  await page.keyboard.down("Enter")
  await ask(page, "replay")
  await expect(card(page)).toBeVisible()
  await expect(input(page)).toBeFocused()
  await page.keyboard.up("Enter")
  await page.keyboard.type("ing ")
  await page.keyboard.press("Escape")
  await expect(card(page)).toBeVisible()
  await expect(input(page)).toBeFocused()
  expect(await logOf(page)).toEqual([])
})

test("refuses a key that is held down", async ({ page }) => {
  await ask(page, "replay")
  await works(page, ONCE)
  const once = button(page, ONCE)
  await once.focus()
  await once.dispatchEvent("keydown", { key: "Enter", repeat: true })
  await once.dispatchEvent("click", { detail: 0 })
  await once.dispatchEvent("keydown", { key: "Escape", repeat: true })
  await expect(card(page)).toBeVisible()
  expect(await logOf(page)).toEqual([])
})

test("waits again after it moved", async ({ page }) => {
  await ask(page, "replay")
  await works(page, ONCE)
  await page.evaluate(() =>
    globalThis.rawbyteChat?.change({
      queue: [{ id: "q", text: "Later", attachments: [] }],
    })
  )
  await expect(page.locator("[data-slot=queue]")).toBeVisible()
  await strike(page, ONCE)
  expect(await logOf(page)).toEqual([])
})

test("does not work while the window has no focus", async ({ page }) => {
  await ask(page, "replay")
  await works(page, ONCE)
  await page.evaluate(() => {
    document.hasFocus = () => false
    window.dispatchEvent(new Event("blur"))
  })
  await isOff(page, ONCE)
  await strike(page, ONCE)
  expect(await logOf(page)).toEqual([])
})

test("allows only after the text was read to its end", async ({ page }) => {
  await ask(page, "long")
  await settled(page)
  await isOff(page, CHANGE)
  await strike(page, CHANGE)
  expect(await logOf(page)).toEqual([])
  await expect(button(page, CHANGE)).toHaveAccessibleDescription(/Read to/)

  await button(page, DECLINE).focus()
  await page.keyboard.press("Shift+Tab")
  await page.keyboard.press("Shift+Tab")
  await page.keyboard.press("Shift+Tab")
  await page.keyboard.press("End")
  await expect(button(page, q("moreBelow"))).toHaveCount(0)
  await expect(card(page).getByText("service-480.")).toBeInViewport()
  await expect(card(page).getByText(/^By allowing it/)).toBeInViewport()
  await works(page, CHANGE)

  // What comes into view later has not been read.
  await page.setViewportSize({ width: 700, height: 700 })
  await isOff(page, CHANGE)
  await settled(page)
  await isOff(page, CHANGE)
  await readToEnd(page)
  await works(page, CHANGE)
  expect(await page.evaluate(() => document.activeElement?.tagName)).not.toBe(
    "BODY"
  )
  await strike(page, CHANGE)
  await expect(card(page)).toHaveCount(0)
})

test("a rule has a question of its own, with the reach that was chosen", async ({
  page,
}) => {
  await ask(page, "replay")
  await expect(card(page)).not.toContainText(q("rule"))
  await settled(page)
  await strike(page, q("kind"))
  await expect(card(page)).toContainText("below /v1/orders/ as Buyer B")
  await expect(card(page)).toBeFocused()
  await strike(page, KIND)
  expect(await logOf(page)).toEqual([])

  await card(page)
    .getByRole("radio", { name: /This project/ })
    .click()
  await works(page, KIND)
  await strike(page, KIND)
  await expect(card(page)).toHaveCount(0)
  const [entry] = await logOf(page)
  expect(entry).toMatch(
    /^approval apr_replay \{"choice":\{"project_until":\d+\}\}$/
  )

  await ask(page, "replay")
  await settled(page)
  await strike(page, q("kind"))
  await works(page, KIND)
  await strike(page, q("onlyOnce"))
  await works(page, ONCE)
  await strike(page, ONCE)
  await expect(card(page)).toHaveCount(0)
  expect((await logOf(page)).at(-1)).toBe(
    'approval apr_replay {"choice":"once"}'
  )
})

test("a change of the controls shows both sides and has no rule", async ({
  page,
}) => {
  // Even an engine with a mistake must not make the interface offer it.
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    const { approval } = samples.scope
    chat.confirm({
      ...samples.scope,
      approval: { ...approval, choices: ["once", "this_run"] },
    })
  })
  await expect(card(page).getByRole("row")).toHaveCount(4)
  await expect(card(page)).toContainText("*.sample.test")
  await expect(card(page)).toContainText("you state that you have permission")
  await expect(button(page, q("kind"))).toHaveCount(0)
  await expect(button(page, CHANGE)).toBeVisible()
})

test("a question that changed is read again before it can be allowed", async ({
  page,
}) => {
  await ask(page, "scope")
  await settled(page)
  await readToEnd(page)
  await works(page, CHANGE)
  await page.evaluate(() =>
    globalThis.rawbyteChat?.approvals.change("apr_scope", {
      sentence: "Change the scope to everything",
    })
  )
  await strike(page, CHANGE)
  await expect(card(page)).toContainText(q("changed"))
  await expect(card(page)).toContainText("Change the scope to everything")
  await isOff(page, CHANGE)
  await strike(page, CHANGE)
  expect(await logOf(page)).toEqual([])
  await settled(page)
  await readToEnd(page)
  await works(page, CHANGE)
  await strike(page, CHANGE)
  await expect(card(page)).toHaveCount(0)
})

test("a failed answer says so and can be given again", async ({ page }) => {
  await ask(page, "replay")
  await works(page, ONCE)
  await page.evaluate(() =>
    globalThis.rawbyteChat?.approvals.fail("answer", "The engine is busy.")
  )
  await strike(page, ONCE)
  await expect(page.locator("[data-slot=approval-note]")).toHaveText(
    q("answerFailed", { reason: "The engine is busy." })
  )
  expect(await logOf(page)).toEqual([])
  await works(page, ONCE)
  await strike(page, ONCE)
  await expect(card(page)).toHaveCount(0)
})

test("a question that cannot be shown can only be refused or read again", async ({
  page,
}) => {
  await page.evaluate(() =>
    globalThis.rawbyteChat?.approvals.fail("question", "The engine is busy.")
  )
  await ask(page, "replay")
  const problem = page.locator("[data-slot=approval-problem]")
  await expect(problem).toContainText("The engine is busy.")
  await expect(problem.getByRole("button")).toHaveText([
    q("decline"),
    q("tryAgain"),
  ])
  await problem.getByRole("button", { name: q("tryAgain") }).click()
  await expect(card(page)).toBeVisible()
})

test("a question about another choice is never shown", async ({ page }) => {
  await page.evaluate(() => {
    const approvals = globalThis.rawbyteChat?.approvals
    if (!approvals) return
    const { question } = approvals
    approvals.question = (id) => question(id, "this_run")
  })
  await ask(page, "replay")
  await expect(page.locator("[data-slot=approval-problem]")).toContainText(
    q("mismatch")
  )
  await expect(button(page, KIND)).toHaveCount(0)
  await expect(button(page, ONCE)).toHaveCount(0)
})

test("text that grows has to be read again", async ({ page }) => {
  await ask(page, "long")
  await settled(page)
  await readToEnd(page)
  await works(page, CHANGE)
  await card(page).evaluate((section) => {
    const line = document.createElement("p")
    line.style.height = "400px"
    section.querySelector("dl, table, ul")?.append(line)
  })
  await isOff(page, CHANGE)
  await readToEnd(page)
  await works(page, CHANGE)
})

test("ends as a no when the time is over", async ({ page }) => {
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    const { question } = samples.replay
    chat.confirm({
      ...samples.replay,
      question: { ...question, ends: Date.now() + 1_500 },
    })
  })
  await works(page, ONCE)
  await expect(page.locator("[data-slot=approval-note]")).toHaveText(q("over"))
  await isOff(page, ONCE)
  await settled(page)
  await strike(page, ONCE)
  expect(await logOf(page)).toEqual([])
  await page.evaluate(() => globalThis.rawbyteChat?.expire("apr_replay"))
  await expect(card(page)).toHaveCount(0)
  await expect(page.getByText(a("decision.expired"))).toBeVisible()
})

test("a refusal can carry a message, and Escape refuses", async ({ page }) => {
  await ask(page, "replay")
  await button(page, q("withMessage")).click()
  await page.keyboard.type("Use Buyer C")
  // Escape in the field only closes the field.
  await page.keyboard.press("Escape")
  await expect(card(page)).toBeVisible()
  await button(page, q("withMessage")).click()
  await page.keyboard.type("Use Buyer C")
  await page.keyboard.press("Enter")
  await expect(card(page)).toHaveCount(0)
  await expect(thread(page)).toContainText(/Declined .*Buyer B Use Buyer C/)

  await ask(page, "replay")
  await button(page, ONCE).focus()
  await page.keyboard.press("Escape")
  await expect(card(page)).toHaveCount(0)
  expect(await logOf(page)).toEqual([
    'approval apr_replay {"choice":"deny","message":"Use Buyer C"}',
    'approval apr_replay {"choice":"deny","message":null}',
  ])
})

test("the keyboard alone is enough, and a screen reader hears it", async ({
  page,
}) => {
  await ask(page, "replay")
  await expect(
    page.getByRole("alert").filter({
      hasText: a("ask.announce", {
        sentence: "Replay GET /v1/orders/1042 as Buyer B",
      }),
    })
  ).toBeAttached()
  await page.keyboard.press("ControlOrMeta+Shift+A")
  await expect(
    page.getByRole("group", { name: "Replay GET /v1/orders/1042 as Buyer B" })
  ).toBeFocused()
  await works(page, ONCE)
  const once = button(page, ONCE)
  for (let count = 0; count < 12; count += 1) {
    await page.keyboard.press("Tab")
    if (await once.evaluate((one) => one === document.activeElement)) break
  }
  await page.keyboard.press("Enter")
  await expect(card(page)).toHaveCount(0)
  expect(await logOf(page)).toHaveLength(1)
})

test("what waits elsewhere is listed and answered there", async ({ page }) => {
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    chat.confirm(samples.scope, "none")
    chat.confirm(samples.replay, "other")
  })
  const list = page.getByRole("region", { name: a("waiting.title") })
  const rows = list.locator(":scope > ul > li")
  await expect(rows).toHaveCount(2)
  await expect(list).toContainText(a("waiting.noConversation"))
  await expect(card(page)).toHaveCount(0)
  await expect(
    page.getByRole("button", { name: /Questions that wait for you: 2/ })
  ).toBeVisible()

  await list
    .getByRole("button", { name: a("waiting.answer") })
    .first()
    .click()
  await expect(list.getByRole("group")).toBeFocused()
  await settled(page)
  await strike(page, CHANGE)
  expect(await logOf(page)).toEqual([])
  await readToEnd(page)
  await works(page, CHANGE)
  await strike(page, CHANGE)
  await expect(rows).toHaveCount(1)
  await expect(list).toBeFocused()
  expect(await logOf(page)).toEqual(['approval apr_scope {"choice":"once"}'])

  await list.getByRole("button", { name: a("waiting.open") }).click()
  await expect(list).toHaveCount(0)
  await expect(card(page)).toContainText("Replay GET")
})

test("a question gives an answer and can be skipped", async ({ page }) => {
  await ask(page, "question")
  await page.getByRole("radio", { name: /Buyer A/ }).click()
  await button(page, a("question.answer")).click()
  await ask(page, "question")
  await button(page, a("question.skip")).click()
  await expect(page.locator("[data-slot=question]")).toHaveCount(0)
  expect(await logOf(page)).toEqual([
    'question qst_account {"kind":"answer","choices":["a"],"text":null}',
    'question qst_account {"kind":"skip"}',
  ])
})

test("a half-written answer stays when an approval arrives", async ({
  page,
}) => {
  await ask(page, "question")
  const field = page.getByRole("textbox", { name: a("question.text") })
  await field.fill("It is")
  await ask(page, "replay")
  await expect(field).toHaveValue("It is")
  await expect(card(page)).toHaveCount(0)
})

test("every kind fits into a small window", async ({ page }) => {
  for (const [width, height] of [
    [360, 600],
    // A window of 720 by 900 pixels at 200 percent.
    [360, 450],
  ] as const) {
    await page.setViewportSize({ width, height })
    for (const [sample, allow] of [
      ["replay", ONCE],
      ["scope", CHANGE],
      ["hostile", "Delete for good"],
    ] satisfies [Sample, string][]) {
      // A pointer over the conversation leaves less room for the question.
      await page.mouse.move(0, 0)
      await ask(page, sample)
      await settled(page)
      // In the lowest window the question itself has to be scrolled.
      for (const name of [DECLINE, allow]) {
        if (height < 600) await button(page, name).scrollIntoViewIfNeeded()
        await expect(button(page, name)).toBeInViewport({ ratio: 0.95 })
      }
      expect(await measure(page), `${sample} ${height}`).toEqual([])
      expect(await audit(page), `${sample} ${height}`).toEqual([])
      await readToEnd(page)
      await works(page, allow)
      await button(page, DECLINE).scrollIntoViewIfNeeded()
      await settled(page)
      await strike(page, DECLINE)
      await expect(card(page)).toHaveCount(0)
    }
  }
})
