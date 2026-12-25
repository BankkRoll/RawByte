/** The agent: conversations, controls beside the prompt, and everything that asks a person. */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { en } from "../src/messages/en.ts"
import {
  ask,
  card,
  input,
  logOf,
  openFull,
  type Sample,
  settled,
  thread,
} from "./agent-page.ts"
import { audit, expect, measure, test, THEMES, WIDTHS } from "./app-page.ts"

const button = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name, exact: typeof name === "string" })

/** Keeps pictures for a person to look at. */
async function shoot(page: Page, name: string): Promise<void> {
  if (!process.env.RAWBYTE_SHOTS) return
  await page.screenshot({ path: `${process.env.RAWBYTE_SHOTS}/${name}.png` })
}

test.describe("look", () => {
  const SCENES: Readonly<
    Record<string, { chat?: string; prepare?: (page: Page) => Promise<void> }>
  > = {
    run: {},
    tools: {
      chat: "tools",
      prepare: async (page) => {
        const closed = page.locator(
          "[data-slot=tool] [aria-expanded=false][data-slot=collapsible-trigger]"
        )
        while ((await closed.count()) > 0) await closed.first().click()
      },
    },
    hostile: { chat: "hostile" },
    empty: { chat: "empty" },
    confirmation: { prepare: (page) => ask(page, "replay") },
    change: { prepare: (page) => ask(page, "scope") },
    question: { prepare: (page) => ask(page, "question") },
    model: { prepare: (page) => button(page, /^Model:/).click() },
    permissions: { prepare: (page) => button(page, /^Permissions:/).click() },
    context: { prepare: (page) => button(page, /^Context/).click() },
    attach: { prepare: (page) => button(page, a("composer.attach")).click() },
    preview: {
      prepare: async (page) => {
        await input(page).fill("Test the orders")
        await button(page, a("composer.preview")).click()
        await expect(page.getByRole("dialog")).toContainText("api.sample.test")
      },
    },
    find: {
      prepare: async (page) => {
        await button(page, a("chat.find")).click()
        await page.getByRole("textbox", { name: a("chat.find") }).fill("buyer")
        await expect(page.getByText("2 of 2")).toBeVisible()
      },
    },
    limit: {
      prepare: (page) =>
        page.evaluate(() =>
          globalThis.rawbyteChat?.change({
            obstacle: {
              kind: "limit_reached",
              limit: "spending",
              used: "$2.00",
              allowed: "$2.00",
            },
          })
        ),
    },
  }

  for (const theme of THEMES) {
    for (const [name, { chat = "run", prepare }] of Object.entries(SCENES)) {
      test(`${name} in ${theme}`, async ({ page, open }) => {
        await page.setViewportSize({ width: 1440, height: 900 })
        await open({ theme, hash: `#lab?chat=${chat}` })
        await openFull(page)
        await prepare?.(page)
        expect.soft(await audit(page)).toEqual([])
        for (const width of [360, 1024, ...WIDTHS]) {
          await page.setViewportSize({ width, height: width < 600 ? 740 : 900 })
          await expect(async () => {
            expect(await measure(page), String(width)).toEqual([])
          }).toPass({ timeout: 5_000 })
          if ([360, 1024, 1920].includes(width)) {
            await shoot(page, `agent-${name}-${width}-${theme}`)
          }
        }
      })
    }
  }
})

test("without a model the panel says so and leads to the settings", async ({
  page,
  open,
}) => {
  await open()
  await page.keyboard.press("ControlOrMeta+J")
  const panel = page.getByRole("complementary", { name: en["panel.label"] })
  await expect(panel).toContainText(en["panel.agentTitle"])
  await expect(panel.locator("[data-slot=conversation]")).toHaveCount(0)
  await panel.getByRole("button", { name: en["panel.agentConnect"] }).click()
  await expect(
    page.getByRole("tab", { name: en["area.settings"] })
  ).toBeVisible()
})

test.describe("conversations", () => {
  test.beforeEach(async ({ page, open }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await open({ hash: "#lab" })
    await openFull(page)
  })

  test("answers, queues and stops", async ({ page }) => {
    await input(page).fill("Go on")
    await input(page).press("Enter")
    await expect(input(page)).toHaveValue("")
    await expect(page.getByText(a("message.waiting"))).toBeVisible()
    await input(page).fill("And then this")
    await button(page, a("composer.queue")).click()
    await expect(page.locator("[data-slot=queue]")).toContainText(
      "And then this"
    )
    await button(page, a("composer.removeQueued")).click()
    await expect(page.locator("[data-slot=queue]")).toHaveCount(0)
    await button(page, a("composer.stop")).click()
    await expect(page.getByText(a("message.stopped"))).toBeVisible()
    await expect(button(page, a("composer.stop"))).toHaveCount(0)
  })

  test("keeps the message when it cannot be sent", async ({ page }) => {
    await input(page).fill("fail")
    await input(page).press("Enter")
    await expect(
      page.getByText(a("chat.failed", { reason: "The engine is busy." }))
    ).toBeVisible()
    await expect(input(page)).toHaveValue("fail")
  })

  test("sends nothing for an empty message or while a limit is reached", async ({
    page,
  }) => {
    const messages = page.locator("[data-slot=chat-message]")
    const count = await messages.count()
    await input(page).press("Enter")
    await page.evaluate(() =>
      globalThis.rawbyteChat?.change({ obstacle: { kind: "mode_off" } })
    )
    await input(page).fill("Hello")
    await input(page).press("Enter")
    await expect(
      page.getByRole("status").filter({ hasText: a("obstacle.modeOff") })
    ).toBeVisible()
    await expect(input(page)).toHaveValue("Hello")
    expect(await messages.count()).toBe(count)
  })

  test("renames, searches, branches and deletes", async ({ page }) => {
    const history = page.getByRole("navigation", { name: a("history.title") })
    await button(page, a("part.branch")).click()
    await expect(history.getByText(a("history.branched"))).toBeAttached()

    await button(page, a("chat.menu")).last().click()
    await page.getByRole("menuitem", { name: a("chat.rename") }).click()
    await page.getByRole("textbox", { name: a("chat.name") }).fill("Invoices")
    await button(page, a("chat.save")).click()
    await expect(history).toContainText("Invoices")

    await history.getByRole("searchbox").fill("invoices")
    await expect(history.getByRole("listitem")).toHaveCount(1)
    await history.getByRole("searchbox").fill("nothing like this")
    await expect(history).toContainText(
      a("history.noMatch", { text: "nothing like this" })
    )
    await history.getByRole("searchbox").fill("")

    await button(page, a("chat.menu")).last().click()
    await page.getByRole("menuitem", { name: a("chat.delete") }).click()
    await page
      .getByRole("alertdialog")
      .getByRole("button", { name: a("chat.delete") })
      .click()
    await expect(page.getByText(a("empty.title"))).toBeVisible()
    await expect(history).not.toContainText("Invoices")
  })

  test("a new conversation keeps the unsent text of the old one", async ({
    page,
  }) => {
    const history = page.getByRole("navigation", { name: a("history.title") })
    await input(page).fill("Not sent yet")
    await button(page, a("chat.new")).click()
    await expect(input(page)).toHaveValue("")
    await page.getByText("Map the API and list what needs a login").click()
    await expect(input(page)).toHaveValue(/^Map the API/)
    await expect(input(page)).toBeFocused()
    await history.getByText("Order access between buyers").click()
    await expect(input(page)).toHaveValue("Not sent yet")
  })

  test("attaches from the project and shows what leaves the computer", async ({
    page,
  }) => {
    await button(page, a("composer.attach")).click()
    await page.getByRole("option", { name: /orders\/1041/ }).click()
    await page.keyboard.press("Escape")
    await expect(page.locator("[data-slot=attachments]").last()).toContainText(
      "GET /v1/orders/1041"
    )
    await input(page).fill("Look at this")
    await button(page, a("composer.preview")).click()
    const dialog = page.getByRole("dialog")
    await expect(dialog).toContainText("[removed: bearer token]")
    await expect(dialog).toContainText("bearer token (1), cookie (1)")
    await dialog.getByRole("button", { name: a("preview.send") }).click()
    await expect(dialog).toHaveCount(0)
    await expect(input(page)).toHaveValue("")
  })

  test("a model offers only its own options, and local only blocks the others", async ({
    page,
  }) => {
    await button(page, /^Model:/).click()
    const list = page.locator("[data-slot=popover-content]")
    await expect(list.getByText(a("model.effort"))).toBeVisible()
    await expect(list).toContainText(en["connect.claudeCode"])
    await expect(list).toContainText(en["connect.claudeCodeText"])
    await expect(list).toContainText(
      a("model.signedOut", { command: "claude" })
    )
    await expect(list.locator("img, input[type=password]")).toHaveCount(0)
    await list.getByRole("option", { name: /sample-mini/ }).click()
    await expect(list.getByText(a("model.effort"))).toHaveCount(0)
    await expect(
      list.getByText(a("model.thinking"), { exact: true })
    ).toHaveCount(0)
    await list.getByRole("switch", { name: a("model.localOnly") }).click()
    await expect(list).toContainText(a("model.blocked"))
    await expect(
      list.getByRole("option", { name: /Sample Large 2/ })
    ).toHaveCount(0)
  })

  test("changes the mode and revokes a rule", async ({ page }) => {
    await button(page, /^Permissions:/).click()
    await page.getByRole("radio", { name: a("mode.watch") }).click()
    await expect(button(page, /^Permissions: Watch/)).toBeAttached()
    await button(page, /^Revoke/).click()
    await expect(page.getByText(a("rules.none"))).toBeVisible()
  })
})

test.describe("confirmations", () => {
  const once = (page: Page) => button(page, a("ask.once"))

  /** Presses the mouse button at once, without the waiting of Playwright. */
  async function strike(page: Page, name: string): Promise<void> {
    const box = await button(page, name).boundingBox()
    if (!box) throw new Error(`${name} is not visible`)
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
  }

  test.beforeEach(async ({ page, open }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await open({ hash: "#lab" })
    await openFull(page)
  })

  test("refuse a click that comes too early and accept a deliberate one", async ({
    page,
  }) => {
    await ask(page, "replay")
    await strike(page, a("ask.once"))
    expect(await logOf(page)).toEqual([])
    await expect(card(page)).toBeVisible()
    await settled(page)
    await strike(page, a("ask.once"))
    await expect(card(page)).toHaveCount(0)
    expect(await logOf(page)).toEqual([
      'confirmation apr_replay {"choice":"once"}',
    ])
  })

  test("never appear under the pointer", async ({ page }) => {
    const box = await thread(page).boundingBox()
    if (!box) throw new Error("There is no conversation.")
    const places = [0.02, 0.2, 0.45, 0.55, 0.8, 0.98]
    for (const place of places) {
      const x = box.x + box.width / 2
      const y = box.y + box.height * place
      await page.mouse.move(x, y)
      await ask(page, "replay")
      await expect(card(page)).toBeVisible()
      const isUnder = await page.evaluate(
        ([left, top]) =>
          document
            .elementFromPoint(left, top)
            ?.closest("[data-slot=confirmation]") !== null,
        [x, y] as const
      )
      expect(isUnder, `pointer at ${place}`).toBe(false)
      await settled(page)
      await strike(page, a("ask.decline"))
      await expect(card(page)).toHaveCount(0)
      await page.mouse.move(x, y)
    }
  })

  test("the next one does not take the place of the last answer", async ({
    page,
  }) => {
    await ask(page, "replay")
    await ask(page, "scope")
    await settled(page)
    await expect(card(page)).toContainText(a("ask.position", { count: 2 }))
    await strike(page, a("ask.once"))
    await expect(card(page)).toContainText("Change the scope")
    await page.mouse.down()
    await page.mouse.up()
    expect(await logOf(page)).toHaveLength(1)
    await expect(card(page)).toBeVisible()
  })

  test("take no focus and no key from somebody who is writing", async ({
    page,
  }) => {
    await input(page).fill("I am writ")
    await page.keyboard.down("Enter")
    await ask(page, "replay")
    await expect(input(page)).toBeFocused()
    await page.keyboard.up("Enter")
    await page.keyboard.type("ing ")
    await expect(card(page)).toBeVisible()
    await expect(input(page)).toBeFocused()
    expect(await logOf(page)).toEqual([])
  })

  test("refuse a key that is held down", async ({ page }) => {
    await ask(page, "replay")
    await settled(page)
    await once(page).focus()
    await once(page).dispatchEvent("keydown", { key: "Enter", repeat: true })
    await once(page).dispatchEvent("click", { detail: 0 })
    expect(await logOf(page)).toEqual([])
  })

  test("wait again after they moved", async ({ page }) => {
    await ask(page, "replay")
    await settled(page)
    await page.evaluate(() =>
      globalThis.rawbyteChat?.change({
        queue: [{ id: "q", text: "Later", attachments: [] }],
      })
    )
    await expect(page.locator("[data-slot=queue]")).toBeVisible()
    await strike(page, a("ask.once"))
    expect(await logOf(page)).toEqual([])
  })

  test("do not work while the window has no focus", async ({ page }) => {
    await ask(page, "replay")
    await settled(page)
    await page.evaluate(() => {
      document.hasFocus = () => false
      window.dispatchEvent(new Event("blur"))
    })
    await expect(card(page)).not.toHaveAttribute("data-ready")
    await strike(page, a("ask.once"))
    expect(await logOf(page)).toEqual([])
  })

  test("a rule is written out, and its reach is chosen", async ({ page }) => {
    await ask(page, "replay")
    await expect(card(page)).toContainText(
      "Replay GET requests to api.sample.test below /v1/orders/ as Buyer B."
    )
    await card(page)
      .getByRole("radio", { name: /This project/ })
      .click()
    await settled(page)
    await strike(page, a("ask.kind"))
    await expect(card(page)).toHaveCount(0)
    const [entry] = await logOf(page)
    expect(entry).toMatch(/"choice":"kind","reach":\{"kind":"project"/)
  })

  test("a change of the controls shows both sides and has no rule", async ({
    page,
  }) => {
    // Even an engine with a mistake must not make the interface offer it.
    await page.evaluate(() => {
      const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
      if (chat && samples) {
        chat.confirm({ ...samples.scope, rule: samples.replay.rule })
      }
    })
    await expect(card(page).getByRole("row")).toHaveCount(4)
    await expect(card(page)).toContainText("*.sample.test")
    await expect(button(page, a("ask.kind"))).toHaveCount(0)
    await expect(button(page, a("ask.confirmChange"))).toBeVisible()
  })

  test("a refusal can carry a message", async ({ page }) => {
    await ask(page, "replay")
    await button(page, a("ask.withMessage")).click()
    await page.keyboard.type("Use Buyer C")
    await page.keyboard.press("Enter")
    await expect(card(page)).toHaveCount(0)
    expect(await logOf(page)).toEqual([
      'confirmation apr_replay {"choice":"decline","message":"Use Buyer C"}',
    ])
  })

  test("words of the requester stand apart from those of Rawbyte", async ({
    page,
  }) => {
    await ask(page, "scope")
    const title = a("ask.statement", { requester: "Claude Code" })
    await expect(card(page)).toContainText(title)
    await expect(card(page).getByRole("heading")).toHaveText(
      "Change the scope of this project"
    )
    await expect(card(page).getByRole("heading")).not.toContainText("approved")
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
    await expect(card(page)).toBeFocused()
    await settled(page)
    for (let count = 0; count < 12; count += 1) {
      await page.keyboard.press("Tab")
      if (await once(page).evaluate((one) => one === document.activeElement)) {
        break
      }
    }
    await page.keyboard.press("Enter")
    await expect(card(page)).toHaveCount(0)
    expect(await logOf(page)).toHaveLength(1)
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

  test("a half-written answer stays when a confirmation arrives", async ({
    page,
  }) => {
    await ask(page, "question")
    const field = page.getByRole("textbox", { name: a("question.text") })
    await field.fill("It is")
    await ask(page, "replay")
    await expect(field).toHaveValue("It is")
    await expect(card(page)).toHaveCount(0)
  })

  test("all of the samples fit into a small window", async ({ page }) => {
    await page.setViewportSize({ width: 360, height: 600 })
    for (const sample of ["replay", "scope"] satisfies Sample[]) {
      await ask(page, sample)
      const last = button(
        page,
        a(sample === "scope" ? "ask.confirmChange" : "ask.once")
      )
      await expect(last).toBeInViewport({ ratio: 1 })
      await expect(button(page, a("ui.moreBelow"))).toBeVisible()
      await settled(page)
      await strike(page, a("ask.decline"))
      await expect(card(page)).toHaveCount(0)
    }
  })
})
