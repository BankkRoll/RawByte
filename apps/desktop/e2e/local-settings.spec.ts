/** The settings that work without the engine: the name for the AI, and removing data. */
import type { Page } from "@playwright/test"

import type { MemoryRemoval } from "../src/gallery/removal/memory-removal.ts"
import { en } from "../src/messages/en.ts"
import { r } from "../src/messages/removal.ts"
import { w } from "../src/messages/welcome.ts"
import { STORAGE_KEY } from "../src/welcome/store.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"

const WINDOWS = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/140"
const LINUX = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 Safari/605"
const MACOS = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605"

async function openGroup(page: Page, group: "ai" | "privacy") {
  await page
    .getByRole("navigation", { name: en["rail.label"], exact: true })
    .getByRole("button", { name: en["area.settings"], exact: true })
    .click()
  await page
    .getByRole("navigation", { name: en["settings.groups"] })
    .getByRole("button", { name: en[`settings.${group}`], exact: true })
    .click()
}

const nameField = (page: Page) =>
  page.getByRole("textbox", { name: w("ready.name") })
const storedName = (page: Page) =>
  page.evaluate(
    (key) =>
      (
        JSON.parse(localStorage.getItem(key) ?? "{}") as {
          answers: { name: string }
        }
      ).answers.name,
    STORAGE_KEY
  )
const box = (page: Page, name: RegExp) => page.getByRole("checkbox", { name })
const section = (page: Page) => page.getByRole("region", { name: r("title") })
const remove = (page: Page) =>
  section(page).getByRole("button", { name: r("remove"), exact: true })
const question = (page: Page) => page.locator("[data-slot=confirmation]")
async function allowRemoval(page: Page) {
  const allow = question(page).getByRole("button", {
    name: "Delete",
    exact: true,
  })
  await expect(allow).not.toHaveAttribute("aria-disabled")
  await allow.click()
}
/** Waits for the lab, and makes its next calls go wrong. */
const setFault = (page: Page, fault: MemoryRemoval["fault"]) =>
  page.waitForFunction((value) => {
    if (!globalThis.rawbyteRemoval) return false
    globalThis.rawbyteRemoval.fault = value
    return true
  }, fault)
const requests = (page: Page) =>
  page.evaluate(() => globalThis.rawbyteRemoval?.requests)

test("a narrow window scrolls the groups without a scrollbar", async ({
  page,
  open,
}) => {
  await open()
  await openGroup(page, "ai")
  await page.setViewportSize({ width: 600, height: 800 })
  const groups = page.getByRole("navigation", { name: en["settings.groups"] })
  const bar = () =>
    groups.evaluate((nav: HTMLElement) => nav.offsetHeight - nav.clientHeight)
  expect(await bar()).toBe(0)
  await groups.hover()
  await page.mouse.wheel(0, 2000)
  await expect(
    groups.getByRole("button", { name: en["settings.advanced"], exact: true })
  ).toBeInViewport({ ratio: 1 })
})

test("changes and removes the name for the AI", async ({ page, open }) => {
  await open()
  await openGroup(page, "ai")
  await nameField(page).fill("  Ada \u202E Lovelace ")
  await nameField(page).press("Enter")
  await expect(
    page.getByText(en["settings.saved"], { exact: true })
  ).toBeVisible()
  await expect(nameField(page)).toHaveValue("Ada Lovelace")
  expect(await storedName(page)).toBe("Ada Lovelace")

  await nameField(page).fill("Grace")
  await page.keyboard.press("Tab")
  await expect.poll(() => storedName(page)).toBe("Grace")

  await page
    .getByRole("button", { name: `Reset ${w("ready.name")}`, exact: true })
    .click()
  await expect(nameField(page)).toHaveValue("")
  expect(await storedName(page)).toBe("")
})

test("says when the name was not saved", async ({ page, open }) => {
  await open()
  await openGroup(page, "ai")
  await page.evaluate(() => {
    Storage.prototype.setItem = () => {
      throw new Error("full")
    }
  })
  await nameField(page).fill("Ada")
  await nameField(page).press("Enter")
  await expect(page.getByText(en["settings.notSaved"])).toBeVisible()
  await expect(nameField(page)).toHaveValue("Ada")
})

test.describe("on Windows", () => {
  test.use({ userAgent: WINDOWS })

  test("leaves the data to the uninstaller", async ({ page, open }) => {
    await open({ hash: "#lab" })
    await openGroup(page, "privacy")
    await expect(section(page).getByText(r("windows"))).toBeVisible()
    await expect(section(page).getByRole("checkbox")).toHaveCount(0)
  })
})

test.describe("on Linux", () => {
  test.use({ userAgent: LINUX })

  test("offers nothing while nobody can look", async ({ page, open }) => {
    await open()
    await openGroup(page, "privacy")
    await expect(section(page).getByText(r("unavailable"))).toBeVisible()
    await expect(section(page).getByRole("button")).toHaveCount(0)
  })

  for (const theme of THEMES) {
    test(`the choices at every size in ${theme}`, async ({ page, open }) => {
      await open({ theme, hash: "#lab" })
      await openGroup(page, "privacy")
      await expect(remove(page)).toBeVisible()
      for (const [width, height] of [
        [1440, 900],
        [960, 600],
        [480, 300],
      ] as const) {
        await page.setViewportSize({ width, height })
        expect.soft(await measure(page), `${width}`).toEqual([])
        expect.soft(await audit(page), `${width}`).toEqual([])
      }
      await box(page, /^Projects \(2\)/).check()
      await remove(page).click()
      await expect(question(page)).toContainText("cannot be undone")
      await expect(page.getByRole("alertdialog")).toHaveCount(0)
      expect(await measure(page)).toEqual([])
      expect(await audit(page)).toEqual([])
    })
  }

  test("removes only what is ticked, after a second yes", async ({
    page,
    open,
  }) => {
    await open({ hash: "#lab" })
    await openGroup(page, "privacy")
    for (const each of await section(page).getByRole("checkbox").all()) {
      await expect(each).not.toBeChecked()
    }
    await expect(section(page).getByRole("checkbox")).toHaveCount(4)

    await remove(page).click()
    await expect(section(page).getByRole("alert")).toHaveText(
      r("nothingTicked")
    )

    await box(page, /^Projects/).check()
    await box(page, /system keyring \(3\)/).check()
    await remove(page).press("Enter")
    await expect(question(page)).toContainText("projects, secrets")
    // Refusing has the focus, so a second Enter deletes nothing.
    await expect(
      question(page).getByRole("button", { name: "Do not delete" })
    ).toBeFocused()
    await expect(question(page)).toHaveAttribute("data-ready", "true")
    await page.keyboard.press("Enter")
    await expect(question(page)).toHaveCount(0)
    await expect(section(page).getByRole("status")).toHaveText(r("denied"))
    expect(await requests(page)).toEqual([])

    await remove(page).click()
    await question(page).getByText("cannot be undone").waitFor()
    await page.keyboard.press("Escape")
    await expect(question(page)).toHaveCount(0)
    expect(await requests(page)).toEqual([])

    await remove(page).click()
    await allowRemoval(page)
    await expect(section(page).getByRole("status")).toContainText(
      r("done.linux")
    )
    expect(await requests(page)).toEqual([["projects", "secrets"]])
    await expect(section(page).getByRole("checkbox")).toHaveCount(2)
    await expect(section(page)).not.toContainText(r("done.settings"))
  })

  test("says what is left", async ({ page, open }) => {
    await open({ hash: "#lab" })
    await openGroup(page, "privacy")
    const confirm = async () => {
      await remove(page).click()
      await allowRemoval(page)
    }
    await box(page, /^Projects/).check()
    await setFault(page, "keeps_projects")
    await confirm()
    const status = section(page).getByRole("status")
    await expect(status).toContainText(r("done.partly"))
    await expect(status.getByRole("listitem")).toHaveCount(1)

    await box(page, /^Settings/).check()
    await setFault(page, "remove")
    await confirm()
    await expect(status).toContainText(r("failed"))
    await expect(section(page).getByRole("checkbox")).toHaveCount(4)
  })

  test("never says that nothing is there when it could not look", async ({
    page,
    open,
  }) => {
    await open({ hash: "#lab" })
    await setFault(page, "find")
    await openGroup(page, "privacy")
    await expect(section(page).getByRole("alert")).toContainText(
      r("findFailed")
    )
    await expect(section(page)).not.toContainText(r("empty"))
    await setFault(page, null)
    await section(page)
      .getByRole("button", { name: r("tryAgain") })
      .click()
    await expect(remove(page)).toBeVisible()
  })
})

test.describe("on macOS", () => {
  test.use({ userAgent: MACOS })

  test("names the keychain and the Trash", async ({ page, open }) => {
    await open({ hash: "#lab" })
    await openGroup(page, "privacy")
    await box(page, /macOS keychain/).check()
    await box(page, /^Settings/).check()
    await remove(page).click()
    await allowRemoval(page)
    const status = section(page).getByRole("status")
    await expect(status).toContainText(r("done.macos"))
    await expect(status).toContainText(r("done.settings"))
  })
})
