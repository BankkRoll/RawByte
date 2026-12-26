/** The status of the engine, as the shell of the desktop app reports it. */
import type { Page } from "@playwright/test"

import { q } from "../src/messages/approval.ts"
import { en } from "../src/messages/en.ts"
import { w } from "../src/messages/welcome.ts"
import { expect, test } from "./app-page.ts"

declare global {
  /** Sends one notice as the shell would. Missing until the page listens. */
  var sayAsEngine: ((payload: unknown) => void) | undefined
  /** What the page answered when it was asked about quitting. */
  var quitAnswers: unknown[] | undefined
}

/** Puts a shell behind the page that knows the engine is starting. */
async function addShell(page: Page) {
  await page.addInitScript(() => {
    const handlers = new Map<number, (event: unknown) => void>()
    const engineHandlers: number[] = []
    const quitAnswers: unknown[] = []
    globalThis.quitAnswers = quitAnswers
    const sayAsEngine = (payload: unknown) => {
      for (const id of engineHandlers) {
        handlers.get(id)?.({ event: "engine", id: 1, payload })
      }
    }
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
          input: { event?: string; handler?: number; quit?: boolean }
        ) => {
          if (command === "plugin:event|listen" && input.event === "engine") {
            engineHandlers.push(input.handler ?? 0)
            globalThis.sayAsEngine = sayAsEngine
          }
          if (command === "quit_answer") quitAnswers.push(input.quit)
          return Promise.resolve(
            command === "engine_state" ? { state: { state: "connecting" } } : 1
          )
        },
      },
    })
  })
}

const status = (page: Page) => page.getByRole("contentinfo").getByRole("status")
// The real page asks for the state after it has begun to listen, so it misses nothing. This shell
// has only one answer to that, so it speaks when the page listens.
const listens = (page: Page) =>
  page.waitForFunction(() => globalThis.sayAsEngine !== undefined)
const say = async (page: Page, state: Record<string, string>) => {
  await listens(page)
  await page.evaluate(
    (value) => globalThis.sayAsEngine?.({ state: value }),
    state
  )
}
const leave = async (page: Page, running: number) => {
  await listens(page)
  await page.evaluate(
    (count) => globalThis.sayAsEngine?.({ leaving: { running: count } }),
    running
  )
}
const quitAnswers = (page: Page) => page.evaluate(() => globalThis.quitAnswers)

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

test("closing the app while work runs asks in the window", async ({
  page,
  open,
}) => {
  await addShell(page)
  await open()
  const stay = page.getByRole("button", { name: q("quit.stay") })
  const quit = page.getByRole("button", { name: q("quit.quit"), exact: true })
  await expect(status(page)).toHaveText(en["engine.connecting"])
  await expect(stay).toBeHidden()

  await leave(page, 2)
  await expect(page.getByText(q("quit.many", { count: 2 }))).toBeVisible()
  await expect(stay).toBeFocused()
  await page.keyboard.press("Escape")
  await expect(stay).toBeHidden()
  expect(await quitAnswers(page)).toEqual([false])

  await leave(page, 1)
  await expect(page.getByText(q("quit.one"))).toBeVisible()
  await quit.click()
  await expect(quit).toBeHidden()
  expect(await quitAnswers(page)).toEqual([false, true])
})
