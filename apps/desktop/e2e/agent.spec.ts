/** The agent: conversations, controls beside the prompt, and everything that asks a person. */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { p } from "../src/messages/permissions.ts"
import { en } from "../src/messages/en.ts"
import { ask, button, input, openFull, settled } from "./agent-page.ts"
import { audit, expect, measure, test, THEMES, WIDTHS } from "./app-page.ts"

/** Keeps pictures for a person to look at. */
async function shoot(page: Page, name: string): Promise<void> {
  if (!process.env.RAWBYTE_SHOTS) return
  await page.screenshot({ path: `${process.env.RAWBYTE_SHOTS}/${name}.png` })
}

async function propose(page: Page): Promise<void> {
  await page.evaluate(() => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (chat && samples) chat.propose(samples.plan)
  })
  await expect(page.locator("[data-slot=plan]").last()).toContainText(
    a("plan.waiting")
  )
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
    "hostile-confirmation": { prepare: (page) => ask(page, "hostile") },
    elsewhere: {
      prepare: async (page) => {
        await page.evaluate(() => {
          const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
          if (!chat || !samples) return
          chat.confirm(samples.scope, "none")
          chat.confirm(samples.replay, "other")
        })
        await button(page, a("waiting.answer")).first().click()
        await settled(page)
      },
    },
    question: { prepare: (page) => ask(page, "question") },
    plan: { prepare: propose },
    "plan-changed": {
      prepare: async (page) => {
        await propose(page)
        await button(page, a("plan.remove", { place: 1 })).click()
        await button(page, a("plan.down", { place: 1 })).click()
        await button(page, a("plan.add")).click()
        await page
          .getByRole("textbox", { name: a("plan.field.text") })
          .fill("Write down the result")
      },
    },
    files: {
      prepare: async (page) => {
        await button(page, a("composer.attach")).click()
        await button(page, a("disk.choose")).click()
        await expect(page.getByRole("dialog")).toContainText("dump.sql")
      },
    },
    "file-attached": {
      prepare: async (page) => {
        await button(page, a("composer.attach")).click()
        await button(page, a("disk.choose")).click()
        await button(page, a("disk.attach")).click()
      },
    },
    reviews: {
      prepare: (page) =>
        page.evaluate(() => {
          const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
          if (!chat || !samples) return
          chat.change({ reviews: samples.reviews, coverage: samples.coverage })
        }),
    },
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
    await expect(page.getByText(p("rules.none"))).toBeVisible()
  })
})
