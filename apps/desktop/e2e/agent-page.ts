/** What the tests of the agent share. The memory chat of the lab stands in for the engine. */
import type { Locator, Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { q } from "../src/messages/approval.ts"
import { expect } from "./app-page.ts"

/** The things that the lab can let the agent ask. */
export type Sample = "replay" | "scope" | "hostile" | "long" | "question"

/** Opens the agent in the center of the window. */
export async function openFull(page: Page): Promise<void> {
  await expect(page.locator("#workspace")).toBeVisible()
  await page.keyboard.press("ControlOrMeta+K")
  await page.getByRole("combobox").fill("Open Agent")
  await page.getByRole("option", { name: "Open Agent" }).first().click()
  await expect(input(page)).toBeVisible()
}

/** The field for a message. */
export const input = (page: Page): Locator =>
  page.getByRole("textbox", { name: a("composer.label") })

/** A button by its name. */
export const button = (page: Page, name: string | RegExp): Locator =>
  page.getByRole("button", { name, exact: typeof name === "string" })

/** Presses the mouse button at once, without the waiting of Playwright. */
export async function strike(page: Page, name: string): Promise<void> {
  const box = await button(page, name).boundingBox()
  if (!box) throw new Error(`${name} is not visible`)
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
}

/** The scroll area of the conversation. */
export const thread = (page: Page): Locator =>
  page.locator("[data-slot=conversation] > [role=region]")

/** The confirmation that is shown. */
export const card = (page: Page): Locator =>
  page.locator("[data-slot=confirmation]:visible")

/** Scrolls the text of a confirmation to its end, as allowing needs it. */
export async function readToEnd(page: Page): Promise<void> {
  await expect(async () => {
    await card(page)
      .locator("> :nth-child(2)")
      .evaluate((text) => {
        text.scrollTop = text.scrollHeight
      })
    await expect(
      card(page).getByRole("button", { name: q("moreBelow") })
    ).toHaveCount(0, { timeout: 200 })
  }).toPass()
}

/** Lets the agent ask for something. */
export async function ask(page: Page, sample: Sample): Promise<void> {
  await page.evaluate((name) => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) throw new Error("The lab is not open.")
    if (name === "question") chat.ask(samples.question)
    else chat.confirm(samples[name])
  }, sample)
}

/** What the engine was told so far. */
export const logOf = (page: Page): Promise<string[]> =>
  page.evaluate(() => [...(globalThis.rawbyteChat?.log ?? [])])

/** Waits until the buttons of the confirmation work. */
export async function settled(page: Page): Promise<void> {
  await expect(card(page)).toHaveAttribute("data-ready", "true")
}
