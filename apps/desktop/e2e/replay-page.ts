/** What the tests of Replay share. */
import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { r } from "../src/messages/replay.ts"

export { r }

/** Opens Replay of the lab through the palette. */
export async function openReplay(page: Page): Promise<void> {
  await page.getByRole("grid", { name: en["pane.trafficTable"] }).waitFor()
  await page.keyboard.press("Control+2")
  await page.locator("[data-verdict]").first().waitFor()
}

/** A pane of the screen by its place in the layout. */
export const paneOf = (
  page: Page,
  id: "replayTabs" | "replayVersions" | "replayRequest" | "replayResponse"
) => page.locator(`[data-pane=${id}]`)

export const requestPane = (page: Page) => paneOf(page, "replayRequest")
export const responsePane = (page: Page) => paneOf(page, "replayResponse")

export const command = (page: Page, name: string) =>
  page.getByRole("toolbar").getByRole("button", { name, exact: true })

/** Opens a request of the list by a part of its name. */
export const openRequest = (page: Page, name: string) =>
  paneOf(page, "replayTabs")
    .getByRole("button", { name: new RegExp(`^(?!Actions|Send).*${name}`) })
    .first()
    .click()

/** Shows the request in one of its views. */
export const showRequestAs = (
  page: Page,
  view: "fields" | "raw" | "preview" | "frames"
) =>
  requestPane(page)
    .getByRole("tab", { name: r(`request.${view}`), exact: true })
    .click()

export const pathField = (page: Page) =>
  page.getByRole("textbox", { name: r("fields.path"), exact: true })

export const rawField = (page: Page) =>
  page.getByRole("textbox", { name: r("raw.label") })

export const result = (page: Page) => page.getByTestId("result")

export const versionRow = (page: Page, number: number) =>
  page.locator(`[role=treeitem][data-version="${number}"]`)

/** Sends and waits for the version with this number. */
export async function sendAs(page: Page, number: number): Promise<void> {
  await command(page, en["action.replay.send"]).click()
  await result(page)
    .getByRole("heading", { name: r("response.version", { number }) })
    .waitFor()
}

/** Writes the path of the open request and waits until the gate has answered for it. */
export async function writePath(page: Page, path: string): Promise<void> {
  await pathField(page).fill(path)
  await requestPane(page).locator("[data-verdict]").first().waitFor()
}

/** Reads what the lab stored for a request, one character for each byte. */
export const stored = (page: Page, number = 1) =>
  page.evaluate(
    (place) => globalThis.rawbyteReplay?.stored(`rtb_${place}`).message ?? "",
    number
  )

/** Reads what the servers of the lab got, one character for each byte. */
export const received = (page: Page) =>
  page.evaluate(() => globalThis.rawbyteReplay?.received ?? [])
