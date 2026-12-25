import type { Locator, Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { en } from "../src/messages/en.ts"
import { w, type WelcomeTextKey } from "../src/messages/welcome.ts"
import { acceptance, LEGAL, NEW_STATE } from "../src/welcome/state.ts"
import { STORAGE_KEY } from "../src/welcome/store.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"

const title = (page: Page, key: WelcomeTextKey) =>
  page.getByRole("heading", { level: 1, name: w(key), exact: true })
const button = (page: Page, key: WelcomeTextKey) =>
  page.getByRole("button", { name: w(key), exact: true })
const accept = (page: Page) =>
  page.getByRole("checkbox", { name: w("terms.accept") })
const nameField = (page: Page) => page.getByLabel(w("you.name"))
const choice = (page: Page, name: string) =>
  page.getByRole("radio", { name, exact: true })
const app = (page: Page) =>
  page.getByRole("navigation", { name: en["rail.label"], exact: true })
const stored = (page: Page) =>
  page.evaluate(
    (key) => JSON.parse(localStorage.getItem(key) ?? "null") as unknown,
    STORAGE_KEY
  )

/** Stores a state once, so that a reload keeps what the app wrote since. */
async function seed(page: Page, text: string) {
  await page.addInitScript(
    ([key, value]) => {
      if (localStorage.getItem(key) === null) localStorage.setItem(key, value)
    },
    [STORAGE_KEY, text] as const
  )
}

/** Moves with the Tab key only, and fails when the element cannot be reached. */
async function tabTo(page: Page, target: Locator) {
  for (let press = 0; press < 20; press += 1) {
    if (await target.evaluate((element) => element === document.activeElement))
      return
    await page.keyboard.press("Tab")
  }
  await expect(target).toBeFocused()
}

for (const theme of THEMES) {
  test(`every step at every size in ${theme}`, async ({ page, open }) => {
    await page.setViewportSize({ width: 960, height: 600 })
    await open({ theme, isNew: true })
    const check = async (step: WelcomeTextKey) => {
      await expect(title(page, step)).toBeFocused()
      for (const [width, height] of [
        [1440, 900],
        [480, 300],
        [960, 600],
      ] as const) {
        await page.setViewportSize({ width, height })
        const label = `${step} at ${width}`
        expect.soft(await measure(page), label).toEqual([])
        expect.soft(await audit(page), `${label} axe`).toEqual([])
        if (process.env.RAWBYTE_SHOTS) {
          await page.screenshot({
            path: `${process.env.RAWBYTE_SHOTS}/welcome-${theme}/${step}-${width}.png`,
          })
        }
      }
    }
    await check("terms.title")
    await accept(page).check()
    await button(page, "continue").click()
    await check("you.title")
    await button(page, "continue").click()
    await check("ai.title")
    await choice(page, en["connect.claudeCode"]).check()
    await button(page, "continue").click()
    await check("mode.title")
    await button(page, "continue").click()
    await check("ready.title")
  })
}

test("does not go on without acceptance", async ({ page, open }) => {
  await open({ isNew: true })
  await expect(accept(page)).not.toBeChecked()
  await expect(app(page)).toHaveCount(0)
  await button(page, "continue").click()
  await expect(accept(page)).toBeFocused()
  await expect(accept(page)).toHaveAccessibleDescription(w("terms.required"))
  await expect(page.getByRole("alert")).toHaveText(w("terms.required"))
  expect(await audit(page)).toEqual([])
  // The palette belongs to the app, which must not run behind this page.
  await page.keyboard.press("Control+k")
  await expect(page.getByRole("dialog")).toHaveCount(0)
  await page.reload()
  await expect(title(page, "terms.title")).toBeVisible()

  await accept(page).check()
  await expect(page.getByRole("alert")).toHaveCount(0)
  await button(page, "continue").click()
  await button(page, "back").click()
  await accept(page).uncheck()
  await page.reload()
  await expect(accept(page)).not.toBeChecked()
})

test("the keyboard alone is enough", async ({ page, open }) => {
  await open({ isNew: true })
  await tabTo(page, accept(page))
  await page.keyboard.press("Space")
  await tabTo(page, button(page, "continue"))
  await page.keyboard.press("Enter")
  await expect(title(page, "you.title")).toBeFocused()
  await tabTo(page, nameField(page))
  await page.keyboard.type("Ada")
  await page.keyboard.press("Enter")
  await expect(title(page, "ai.title")).toBeFocused()
  await tabTo(page, choice(page, w("ai.later")))
  // The group chooses the next answer only while the key is down, as it is under a finger.
  await page.keyboard.down("ArrowDown")
  await expect(choice(page, en["connect.apiKey"])).toBeChecked()
  await page.keyboard.up("ArrowDown")
  await tabTo(page, button(page, "continue"))
  await page.keyboard.press("Enter")
  await tabTo(page, choice(page, a("mode.ask")))
  await tabTo(page, button(page, "continue"))
  await page.keyboard.press("Enter")
  await tabTo(page, button(page, "ready.setUp"))
  await page.keyboard.press("Enter")
  await expect(app(page)).toBeVisible()
  await expect(
    page.getByRole("tab", { name: en["area.settings"] })
  ).toHaveAttribute("aria-selected", "true")
  expect(await stored(page)).toMatchObject({
    answers: { name: "Ada", ai: "api_key", mode: "ask" },
    accepted: { ...LEGAL, at: expect.any(String) as unknown },
    isFinished: true,
  })
  await page.reload()
  await expect(app(page)).toBeVisible()
})

test("Back and closing keep every answer", async ({ page, open }) => {
  await open({ isNew: true })
  await accept(page).check()
  await button(page, "continue").click()
  await nameField(page).fill("Ada")
  await page.reload()
  await expect(title(page, "you.title")).toBeFocused()
  await expect(nameField(page)).toHaveValue("Ada")
  await button(page, "continue").click()
  await choice(page, en["connect.local"]).check()
  await button(page, "continue").click()
  await choice(page, a("mode.watch")).check()
  await page.reload()
  await expect(choice(page, a("mode.watch"))).toBeChecked()
  await button(page, "back").click()
  await expect(choice(page, en["connect.local"])).toBeChecked()
  await button(page, "back").click()
  await expect(nameField(page)).toHaveValue("Ada")
  await button(page, "back").click()
  await expect(accept(page)).toBeChecked()
})

test("a theme applies at once", async ({ page, open }) => {
  await open({ theme: "dark", isNew: true })
  await accept(page).check()
  await button(page, "continue").click()
  const color = () =>
    page.evaluate(() => getComputedStyle(document.body).backgroundColor)
  const dark = await color()
  await page
    .getByRole("radio", { name: en["settings.theme.light"], exact: true })
    .click()
  await expect.poll(color).not.toBe(dark)
})

test("a new version of the documents asks only for them", async ({
  page,
  open,
}) => {
  const old = {
    ...NEW_STATE,
    answers: { name: "Ada", ai: "local", mode: "watch" },
    accepted: { ...acceptance(new Date()), terms: "2025-01-01" },
    isFinished: true,
  }
  await seed(page, JSON.stringify(old))
  await open({ isNew: true })
  await expect(title(page, "renewal.title")).toBeFocused()
  await expect(accept(page)).not.toBeChecked()
  await button(page, "continue").click()
  await expect(app(page)).toHaveCount(0)
  await accept(page).check()
  await button(page, "continue").click()
  await expect(app(page)).toBeVisible()
  expect(await stored(page)).toMatchObject({ answers: old.answers })
  await page.reload()
  await expect(app(page)).toBeVisible()
})

for (const text of ["{", "null", '{"isFinished":true}', '"accepted"']) {
  test(`damaged storage asks again: ${text}`, async ({ page, open }) => {
    await seed(page, text)
    await open({ isNew: true })
    await expect(accept(page)).not.toBeChecked()
    await expect(app(page)).toHaveCount(0)
  })
}

test("says when answers cannot be saved, and goes on", async ({
  page,
  open,
}) => {
  await page.addInitScript(() => {
    Storage.prototype.setItem = () => {
      throw new Error("full")
    }
  })
  await open({ isNew: true })
  await accept(page).check()
  await button(page, "continue").click()
  await expect(page.getByRole("alert")).toHaveText(w("saveFailed"))
  await expect(title(page, "you.title")).toBeVisible()
})

test("shows the address when no browser opens", async ({ page, open }) => {
  await page.addInitScript(() => {
    const calls: unknown[] = []
    const invoke = (command: string, values: unknown) => {
      if (command !== "open_page") return Promise.resolve(null)
      calls.push(values)
      return Promise.reject(new Error("no browser"))
    }
    Object.assign(globalThis, {
      isTauri: true,
      calls,
      __TAURI_INTERNALS__: { transformCallback: () => 0, invoke },
    })
  })
  await open({ isNew: true })
  await page
    .getByRole("link", { name: w("page.outside", { name: w("page.terms") }) })
    .click()
  await expect(
    page.getByText("https://bankkroll.github.io/RawByte/terms/")
  ).toBeVisible()
  await expect(button(page, "page.copy")).toBeVisible()
  // SECURITY: the shell gets a name, never an address.
  expect(
    await page.evaluate(() => (globalThis as { calls?: unknown }).calls)
  ).toEqual([{ page: "terms" }])
  expect(await audit(page)).toEqual([])
})
