/** What the tests of the Decoder share. */
import type { Page } from "@playwright/test"

import { d } from "../src/messages/decoder.ts"
import { en } from "../src/messages/en.ts"

export { d }

/** Opens the Decoder of the lab through the palette. */
export async function openDecoder(page: Page): Promise<void> {
  await page.getByRole("grid", { name: en["pane.trafficTable"] }).waitFor()
  await page.keyboard.press("Control+k")
  await page
    .getByPlaceholder(en["palette.placeholder"])
    .fill(en["action.go.decoder"])
  await page.keyboard.press("Enter")
  await page.getByRole("tab", { name: "Decoder" }).waitFor()
}

export const input = (page: Page) =>
  page.getByRole("textbox", { name: d("input.label") })

export const command = (page: Page, name: string) =>
  page.getByRole("toolbar").getByRole("button", { name, exact: true })

/** Adds a transform by its name in the engine. */
export async function add(page: Page, transform: string): Promise<void> {
  await command(page, en["action.decoder.addStep"]).click()
  await page.getByPlaceholder(d("add.placeholder")).fill(transform)
  await page
    .getByRole("option", { name: transform.replaceAll("_", " ") })
    .first()
    .click()
}

export const step = (page: Page, index: number) =>
  page.locator("[data-step]").nth(index)

export const output = (page: Page) =>
  page.locator("[data-pane=decoderOutput] [data-slot=message-viewer]")

/** Puts text into the clipboard and pastes it into the control that has the focus. */
export async function paste(page: Page, text: string): Promise<void> {
  await page.evaluate((value) => navigator.clipboard.writeText(value), text)
  await page.keyboard.press("Control+v")
}

/** Runs one entry of the menu of a step. */
export async function choose(
  page: Page,
  index: number,
  entry: string
): Promise<void> {
  await step(page, index)
    .getByRole("button", { name: d("steps.menu", { place: index + 1 }) })
    .click()
  await page.getByRole("menuitem", { name: entry }).click()
}
