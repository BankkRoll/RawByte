/** What the tests of the proxy and intercept share. */
import type { Page } from "@playwright/test"

import type { MemoryCapture } from "../src/gallery/capture/memory-capture.ts"
import { c } from "../src/messages/capture.ts"
import { en } from "../src/messages/en.ts"

export { c }

type Sample = Parameters<MemoryCapture["arrive"]>[0]

/** Opens the Intercept view of Traffic. */
export const openIntercept = (page: Page) =>
  page
    .getByRole("tablist", { name: "Traffic views" })
    .getByRole("tab", { name: en["view.intercept"], exact: true })
    .click()

/** Opens the proxy settings from the top bar. */
export const openProxySettings = (page: Page) =>
  page
    .getByRole("banner")
    .getByRole("button", { name: new RegExp(en["topBar.openProxy"]) })
    .click()

const untilThere = (page: Page) =>
  page.waitForFunction(() => globalThis.rawbyteCapture !== undefined)

/** Lets items arrive, by the names of their samples. */
export async function arrive(page: Page, ...names: Sample[]) {
  await untilThere(page)
  await page.evaluate((all) => {
    for (const name of all) globalThis.rawbyteCapture?.arrive(name)
  }, names)
}

/** Reads what was decided, in order. */
export const decisions = (page: Page) =>
  page.evaluate(() => globalThis.rawbyteCapture?.decisions)

/** Lets a call of the proxy fail from now on, or none. */
export async function breakCall(page: Page, call: MemoryCapture["fault"]) {
  await untilThere(page)
  await page.evaluate((name) => {
    if (globalThis.rawbyteCapture) globalThis.rawbyteCapture.fault = name
  }, call)
}

export const queue = (page: Page) =>
  page.getByRole("listbox", { name: c("queue.label") })

/** The message that says why an action did not run. */
export const notice = (page: Page, words: string) =>
  page.locator("[data-sonner-toast]").getByText(words)

/** One switch above the queue. */
export const holds = (page: Page, name: Parameters<typeof c>[0]) =>
  page
    .getByRole("group", { name: c("hold.label") })
    .getByRole("switch", { name: c(name), exact: true })
