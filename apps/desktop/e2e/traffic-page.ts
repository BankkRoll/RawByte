/** What the tests of the Traffic screen share. */
import type { Locator, Page } from "@playwright/test"

import { en, type MessageKey } from "../src/messages/en.ts"

/** Fills in a message. */
export const text = (key: MessageKey, values: Record<string, string> = {}) =>
  Object.entries(values).reduce<string>(
    (message, [name, value]) => message.replace(`{${name}}`, value),
    en[key]
  )

export const grid = (page: Page) =>
  page.getByRole("grid", { name: en["pane.trafficTable"] })

/** A row by its place in the table, counted from zero. */
export const rowAt = (page: Page, index: number) =>
  grid(page).locator(`[role=row][aria-rowindex="${index + 2}"]`)

/** The row of one of the prepared exchanges, by a part of its path or host. */
export const rowWith = (page: Page, part: string) =>
  grid(page).locator("[role=row][aria-selected]").filter({ hasText: part })

export const pane = (page: Page, side: "request" | "response") =>
  page.locator(`[data-side=${side}]`)

export const viewer = (within: Locator) =>
  within.locator("[data-slot=message-viewer]")

export const openView = (within: Locator, view: MessageKey) =>
  within.getByRole("tab", { name: en[view], exact: true }).click()

export const selected = (page: Page) =>
  grid(page).locator("[role=row][aria-selected=true]")

/** Adds traffic while the page runs. */
export const arrive = (page: Page, count: number) =>
  page.evaluate((rows) => globalThis.rawbyteLab?.arrive(rows), count)

/** Reads what the page copied last. */
export const copied = (page: Page) =>
  page.evaluate(() => navigator.clipboard.readText())
