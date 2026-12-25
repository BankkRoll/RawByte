/** What the tests of the agent share. The memory chat of the lab stands in for the engine. */
import type { Locator, Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { expect } from "./app-page.ts"

/** The things that the lab can let the agent ask. */
export type Sample = "replay" | "scope" | "question"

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

/** The scroll area of the conversation. */
export const thread = (page: Page): Locator =>
  page.locator("[data-slot=conversation] > [role=region]")

/** The confirmation that is shown. */
export const card = (page: Page): Locator =>
  page.locator("[data-slot=confirmation]")

/** Lets the agent ask for something. */
export async function ask(page: Page, sample: Sample): Promise<void> {
  await page.evaluate((name) => {
    const { rawbyteChat: chat, rawbyteSamples: samples } = globalThis
    if (!chat || !samples) throw new Error("The lab is not open.")
    if (name === "question") chat.ask(samples.question)
    else chat.confirm({ ...samples[name], id: `apr_${name}` })
  }, sample)
}

/** What the engine was told so far. */
export const logOf = (page: Page): Promise<string[]> =>
  page.evaluate(() => [...(globalThis.rawbyteChat?.log ?? [])])

/** Waits until the buttons of the confirmation work. */
export async function settled(page: Page): Promise<void> {
  await expect(card(page)).toHaveAttribute("data-ready", "true")
}
