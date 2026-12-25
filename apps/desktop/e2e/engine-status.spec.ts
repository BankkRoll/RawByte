/** The status of the engine, as the shell of the desktop app reports it. */
import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { w } from "../src/messages/welcome.ts"
import { expect, test } from "./app-page.ts"

declare global {
  /** Sends one notice as the shell would. */
  var sayAsEngine: ((payload: unknown) => void) | undefined
}

/** Puts a shell behind the page that knows the engine is starting. */
async function addShell(page: Page) {
  await page.addInitScript(() => {
    const handlers = new Map<number, (event: unknown) => void>()
    let engineHandler = 0
    globalThis.sayAsEngine = (payload) =>
      handlers.get(engineHandler)?.({ event: "engine", id: 1, payload })
    Object.assign(globalThis, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => undefined },
      __TAURI_INTERNALS__: {
        transformCallback: (handler: (event: unknown) => void) => {
          handlers.set(handlers.size + 1, handler)
          return handlers.size
        },
        invoke: (
          command: string,
          input: { event?: string; handler?: number }
        ) => {
          if (command === "plugin:event|listen" && input.event === "engine") {
            engineHandler = input.handler ?? 0
          }
          return Promise.resolve(
            command === "engine_state" ? { state: { state: "connecting" } } : 1
          )
        },
      },
    })
  })
}

const status = (page: Page) => page.getByRole("contentinfo").getByRole("status")
const say = (page: Page, state: Record<string, string>) =>
  page.evaluate((value) => globalThis.sayAsEngine?.({ state: value }), state)

test("the frame follows the engine", async ({ page, open }) => {
  await addShell(page)
  await open()
  await expect(status(page)).toHaveText(en["engine.connecting"])
  await say(page, { state: "ready" })
  await expect(status(page)).toHaveText(en["engine.connected"])
  await say(page, { state: "failed", reason: "It does not start." })
  await expect(status(page)).toHaveText(en["engine.disconnected"])
})

test("the note of the first start goes away with a running engine", async ({
  page,
  open,
}) => {
  await addShell(page)
  await open({ isNew: true })
  await page.getByRole("checkbox").check()
  for (let step = 0; step < 3; step += 1) {
    await page.getByRole("button", { name: w("continue"), exact: true }).click()
  }
  const note = page.getByText(en["engine.explanation"])
  await expect(page.getByText(w("ready.text"))).toBeVisible()
  await expect(note).toBeHidden()
  await say(page, { state: "failed", reason: "It does not start." })
  await expect(note).toBeVisible()
  await say(page, { state: "ready" })
  await expect(note).toBeHidden()
})
