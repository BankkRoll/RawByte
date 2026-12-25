/** Plans that a person changes, things that are handed to the agent, and dialogs of the app. */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { q } from "../src/messages/approval.ts"
import { en } from "../src/messages/en.ts"
import {
  ask,
  button,
  card,
  input,
  logOf,
  openFull,
  strike,
} from "./agent-page.ts"
import { audit, expect, test } from "./app-page.ts"
import { openView, pane, rowAt, viewer } from "./traffic-page.ts"

const NO_MODEL = "without a model, Traffic says what is missing"

const plan = (page: Page) => page.locator("[data-slot=plan]").last()
const steps = (page: Page) => plan(page).locator("[data-step]")
const texts = (page: Page) => steps(page).locator("p:first-child")
const attached = (page: Page) => page.locator("[data-slot=attachments]").last()

async function propose(page: Page, change = {}): Promise<void> {
  await page.evaluate((more) => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) throw new Error("The lab is not open.")
    chat.propose({ ...samples.plan, ...more })
  }, change)
  await expect(plan(page)).toContainText(a("plan.waiting"))
}

/** Presses the approval as soon as it works. */
async function approve(page: Page, name: string): Promise<void> {
  const last = button(page, name)
  await last.scrollIntoViewIfNeeded()
  await expect(last).not.toHaveAttribute("aria-disabled", "true")
  await strike(page, name)
}

/** What the engine got as the plan. */
async function answered(page: Page): Promise<unknown> {
  await expect.poll(() => logOf(page)).toHaveLength(1)
  const [entry = ""] = await logOf(page)
  return JSON.parse(entry.replace(/^plan \d+ /, ""))
}

const focused = (page: Page) =>
  page.evaluate(() => document.activeElement?.getAttribute("aria-label"))

test.beforeEach(async ({ page, open }, { title }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await open({ hash: title === NO_MODEL ? "#lab?chat=none" : "#lab" })
})

test(NO_MODEL, async ({ page }) => {
  await rowAt(page, 0).click()
  await rowAt(page, 0).click({ button: "right" })
  const item = page.getByRole("menuitem", {
    name: en["action.traffic.askAgent"],
  })
  await expect(item).toHaveAttribute("aria-disabled", "true")
  await expect(item).toContainText(en["unavailable.noAgent"])
})

test.describe("a plan", () => {
  test.beforeEach(async ({ page }) => {
    await openFull(page)
    await propose(page)
  })

  test("is approved exactly as the agent wrote it when nobody changes it", async ({
    page,
  }) => {
    await approve(page, a("plan.approve"))
    expect(await answered(page)).toEqual({
      approve: true,
      steps: await page.evaluate(() =>
        globalThis.rawbyteSamples?.plan.steps.map((step) => ({
          id: step.id,
          text: step.text.untrusted_content,
          requests: step.requests,
          targets: step.targets.map((target) => target.untrusted_content),
        }))
      ),
      budget: {
        requests: 40,
        minutes: 15,
        cost: { amount: 0.5, currency: "USD", is_estimate: true },
      },
    })
    await expect(plan(page)).toContainText(a("plan.approved"))
  })

  test("is changed with the pointer, and the engine gets what is on screen", async ({
    page,
  }) => {
    await button(page, a("plan.edit", { place: 2 })).click()
    const field = page.getByRole("textbox", { name: a("plan.field.text") })
    await expect(field).toBeFocused()
    await expect(field).toHaveValue("Read an invoice of Buyer A as Buyer B")
    await field.fill("Read one invoice")
    await page
      .getByRole("textbox", { name: a("plan.field.targets") })
      .fill("api.sample.test/v1/invoices/77")
    await page
      .getByRole("textbox", { name: a("plan.field.requests") })
      .fill("3")
    await button(page, a("plan.done")).click()
    await expect(steps(page).nth(1)).toContainText(a("plan.tag.changed"))
    await expect(steps(page).nth(1)).toContainText(a("plan.was"))

    await button(page, a("plan.remove", { place: 3 })).click()
    await expect(
      plan(page).getByRole("region", { name: a("plan.removed") })
    ).toContainText("Repeat with a new session")

    await button(page, a("plan.add")).click()
    await field.fill("Write down the result")
    await button(page, a("plan.done")).click()
    await plan(page)
      .getByRole("textbox", { name: a("plan.requests"), exact: true })
      .fill("12")
    await page.keyboard.press("Enter")
    expect(await logOf(page)).toEqual([])
    await expect(plan(page).locator("[data-slot=plan-changes]")).toHaveText(
      a("plan.changes", { count: 4 })
    )

    await approve(page, a("plan.approveChanged"))
    expect(await answered(page)).toMatchObject({
      approve: true,
      steps: [
        { id: "w1" },
        {
          id: "w2",
          text: "Read one invoice",
          requests: 3,
          targets: ["api.sample.test/v1/invoices/77"],
        },
        { id: null, text: "Write down the result", requests: 0, targets: [] },
      ],
      budget: { requests: 12, minutes: 15 },
    })
    await expect(plan(page)).toContainText(a("plan.origin.changed_by_person"))
    await expect(plan(page)).toContainText(a("plan.origin.added_by_person"))
  })

  test("is changed with the keyboard, which keeps its place", async ({
    page,
  }) => {
    await button(page, a("plan.down", { place: 1 })).focus()
    await page.keyboard.press("Enter")
    await expect(texts(page).nth(1)).toContainText("Find invoice requests")
    expect(await focused(page)).toBe(a("plan.down", { place: 2 }))
    await expect(
      page.getByText(a("plan.said.moved", { place: 2, most: 3 }))
    ).toBeAttached()
    await page.keyboard.press("Enter")
    await page.keyboard.press("Enter")
    await expect(texts(page).nth(2)).toContainText("Find invoice requests")
    expect(await focused(page)).toBe(a("plan.down", { place: 3 }))
    await expect(plan(page).getByText(a("plan.tag.moved"))).toHaveCount(1)

    await button(page, a("plan.edit", { place: 1 })).focus()
    await page.keyboard.press("Enter")
    await page.keyboard.press("End")
    await page.keyboard.type(" once")
    await page.keyboard.press("Escape")
    expect(await focused(page)).toBe(a("plan.edit", { place: 1 }))
    await expect(texts(page).first()).toContainText("as Buyer B once")

    await button(page, a("plan.remove", { place: 1 })).focus()
    await page.keyboard.press("Enter")
    expect(await focused(page)).toBe(a("plan.edit", { place: 1 }))
    await button(page, a("plan.restore")).focus()
    await page.keyboard.press("Enter")
    await expect(steps(page)).toHaveCount(3)

    await button(page, a("plan.undo")).focus()
    await page.keyboard.press("Enter")
    await expect(texts(page).first()).toContainText("Find invoice requests")
    await expect(plan(page).locator("[data-slot=plan-changes]")).toHaveCount(0)
  })

  test("cannot be approved with a value that makes no sense", async ({
    page,
  }) => {
    await plan(page)
      .getByRole("textbox", { name: a("plan.minutes"), exact: true })
      .fill("0")
    const last = button(page, a("plan.approveChanged"))
    await expect(last).toHaveAttribute("aria-disabled", "true")
    // Without the wrong value, the button would work from here on.
    await last.scrollIntoViewIfNeeded()
    await expect(plan(page).locator("[data-ready]")).toBeAttached()
    await last.click({ force: true })
    await expect(plan(page)).toContainText(
      a("plan.problem.budgetMinutes", { most: "1,440" })
    )
    expect(await logOf(page)).toEqual([])
  })

  test("that the agent replaces is never approved, and lost changes are named", async ({
    page,
  }) => {
    await button(page, a("plan.remove", { place: 2 })).click()
    const old = button(page, a("plan.approveChanged"))
    await old.scrollIntoViewIfNeeded()
    await expect(old).not.toHaveAttribute("aria-disabled", "true")
    const box = await old.boundingBox()
    if (!box) throw new Error("The button is not visible.")
    await propose(page, { version: 4, stop_when: [] })
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
    expect(await logOf(page)).toEqual([])
    const lost = plan(page).locator("[data-slot=plan-lost]")
    await expect(lost).toContainText("Read an invoice of Buyer A")
    await expect(steps(page)).toHaveCount(3)
    await lost.getByRole("button", { name: a("chat.dismiss") }).click()
    await expect(lost).toHaveCount(0)
    await approve(page, a("plan.approve"))
    await expect.poll(() => logOf(page)).toHaveLength(1)
    expect((await logOf(page))[0]).toMatch(/^plan 4 /)
  })

  test("starts again when its content changes under the same number", async ({
    page,
  }) => {
    await button(page, q("withMessage")).click()
    await page.keyboard.type("Not the invoices")
    const last = button(page, a("plan.approve"))
    await last.scrollIntoViewIfNeeded()
    await expect(last).not.toHaveAttribute("aria-disabled", "true")
    await page.evaluate(() => {
      const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
      if (chat && samples) {
        chat.propose({
          ...samples.plan,
          goal: { untrusted_content: "Delete all invoices" },
        })
      }
    })
    await expect(plan(page)).toContainText("Delete all invoices")
    // The message was about the old content.
    await expect(plan(page).getByLabel(q("message"))).toHaveCount(0)
    await expect(last).toHaveAttribute("aria-disabled", "true")
  })

  test("is declined with a message", async ({ page }) => {
    await plan(page)
      .getByRole("button", { name: q("withMessage") })
      .click()
    await page.keyboard.type("Only read")
    await page.keyboard.press("Enter")
    expect(await answered(page)).toEqual({
      approve: false,
      message: "Only read",
    })
    await expect(plan(page)).toContainText(a("plan.declined"))
  })

  test("keeps its changes on both screens", async ({ page }) => {
    await button(page, a("plan.remove", { place: 1 })).click()
    await page.keyboard.press("ControlOrMeta+J")
    const panel = page.getByRole("complementary", { name: en["panel.label"] })
    await expect(panel.locator("[data-step]")).toHaveCount(2)
  })
})

test.describe("asking about traffic", () => {
  const dialog = (page: Page) => page.getByRole("dialog")

  test("hands over rows, shows what would leave and sends nothing", async ({
    page,
  }) => {
    await rowAt(page, 0).click()
    await rowAt(page, 1).click({ modifiers: ["ControlOrMeta"] })
    await rowAt(page, 1).click({ button: "right" })
    await page
      .getByRole("menuitem", { name: en["action.traffic.askAgent"] })
      .click()
    await expect(dialog(page)).toContainText("api.sample.test")
    await expect(dialog(page)).toContainText("[removed: bearer token]")
    await expect(
      dialog(page).getByRole("button", { name: a("preview.send") })
    ).toBeDisabled()
    await expect(dialog(page)).toContainText(a("composer.empty"))
    await page.keyboard.press("Escape")
    await expect(input(page)).toBeFocused()
    await expect(attached(page).getByRole("listitem")).toHaveCount(2)
    expect(await page.evaluate(() => globalThis.rawbyteChat?.sent.length)).toBe(
      0
    )

    await rowAt(page, 1).click({ button: "right" })
    await page
      .getByRole("menuitem", { name: en["action.traffic.askAgent"] })
      .click()
    await page.keyboard.press("Escape")
    await expect(attached(page).getByRole("listitem")).toHaveCount(2)
  })

  test("names the message or the bytes that go along", async ({ page }) => {
    await rowAt(page, 0).click()
    const request = pane(page, "request")
    const menu = () =>
      request
        .getByRole("button", { name: /^Copy from/ })
        .click()
        .then(() => page.getByRole("menu"))
    await openView(request, "message.raw")
    await expect(
      (await menu()).getByRole("menuitem", {
        name: en["action.message.askSelection"],
      })
    ).toHaveAttribute("aria-disabled", "true")
    await page
      .getByRole("menuitem", { name: en["action.message.askRequest"] })
      .click()
    await expect(dialog(page)).toContainText("Request of ")
    await page.keyboard.press("Escape")

    const box = await viewer(request).boundingBox()
    if (!box) throw new Error("The message is not visible.")
    await page.mouse.dblclick(box.x + 60, box.y + 12)
    await (
      await menu()
    )
      .getByRole("menuitem", { name: en["action.message.askSelection"] })
      .click()
    await expect(dialog(page)).toContainText(/\d+ bytes of the request/)
    await page.keyboard.press("Escape")
    const parts = await page.evaluate(() => globalThis.rawbyteChat?.previewed)
    expect(parts?.at(-1)).toMatchObject({
      side: "request",
      range: { offset: 0, decoded: false },
    })
  })
})

test.describe("files from this computer", () => {
  test("say what they are and where they go, before they are attached", async ({
    page,
  }) => {
    await openFull(page)
    await button(page, a("composer.attach")).click()
    await button(page, a("disk.choose")).click()
    const dialog = page.getByRole("dialog", { name: a("disk.title") })
    await expect(dialog).toContainText("10.0 MB")
    const file = (name: string) =>
      dialog.getByRole("listitem").filter({ hasText: name })
    await expect(file("invoice")).toContainText("Windows program")
    await expect(file("invoice")).toContainText(a("disk.misleading"))
    await expect(file("invoice")).toContainText(a("disk.hidden"))
    await expect(file("invoice").locator("[data-mark]")).toHaveCount(1)
    await expect(file("dump.sql")).toContainText(
      a("disk.tooLarge", { most: "10.0 MB" })
    )
    await expect(file("id_ed25519")).toContainText("Private keys never go")
    await expect(dialog).toContainText(
      a("disk.leaves", {
        count: 2,
        provider: "Sample provider",
        address: "api.sample.test",
      })
    )
    expect(await audit(page)).toEqual([])
    await dialog.getByRole("button", { name: a("disk.attach") }).click()
    await expect(attached(page).getByRole("listitem")).toHaveCount(2)
    await expect(attached(page)).toContainText("scope-notes.md")
    await expect(attached(page)).not.toContainText("dump.sql")
    const note = page.locator("[data-slot=disk-file-note]")
    await expect(note).toContainText("Sample provider (api.sample.test)")

    await button(page, /^Model:/).click()
    await page.getByRole("option", { name: /sample-coder/ }).click()
    await page.keyboard.press("Escape")
    await expect(note).toContainText("reads them here")
    expect(await page.evaluate(() => globalThis.rawbyteChat?.sent.length)).toBe(
      0
    )
  })
})

test("one voice speaks when the panel and the Agent screen are open", async ({
  page,
}) => {
  await openFull(page)
  await page.keyboard.press("ControlOrMeta+J")
  await expect(input(page)).toHaveCount(2)
  await ask(page, "replay")
  await expect(card(page)).toHaveCount(2)
  const text = a("ask.announce", {
    sentence: "Replay GET /v1/orders/1042 as Buyer B",
  })
  const session = await page.context().newCDPSession(page)
  const { nodes } = (await session.send("Accessibility.getFullAXTree")) as {
    nodes: {
      nodeId: string
      parentId?: string
      ignored: boolean
      role?: { value: string }
      name?: { value: string }
      properties?: { name: string; value: { value: unknown } }[]
    }[]
  }
  const byId = new Map(nodes.map((node) => [node.nodeId, node]))
  const isLive = (id: string | undefined): boolean => {
    const node = id === undefined ? undefined : byId.get(id)
    if (!node) return false
    const live = node.properties?.find(({ name }) => name === "live")
    return (
      (live !== undefined && live.value.value !== "off") ||
      isLive(node.parentId)
    )
  }
  const heard = nodes.filter(
    (node) =>
      !node.ignored &&
      node.role?.value === "StaticText" &&
      isLive(node.nodeId) &&
      node.name?.value.includes("Replay GET /v1/orders/1042")
  )
  expect(heard.map((node) => node.name?.value)).toEqual([text])
})

test("reviews and coverage appear only when the engine has them", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1920, height: 1000 })
  await openFull(page)
  const overview = page.getByRole("complementary", {
    name: a("overview.title"),
  })
  const region = (name: string) => overview.getByRole("region", { name })
  await expect(overview).toBeVisible()
  await expect(region(a("overview.reviews"))).toHaveCount(0)
  await expect(region(a("overview.coverage"))).toHaveCount(0)
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) return
    chat.change({ reviews: samples.reviews, coverage: samples.coverage })
  })
  await expect(region(a("overview.reviews"))).toContainText(
    a("overview.verdict.doubts")
  )
  await expect(region(a("overview.coverage"))).toContainText(
    a("overview.tested", { tested: 14, total: 21 })
  )
  expect(await audit(page)).toEqual([])
})
