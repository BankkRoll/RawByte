/** The Permissions page of the settings. */
import type { Page } from "@playwright/test"

import { a } from "../src/messages/agent.ts"
import { en } from "../src/messages/en.ts"
import { p } from "../src/messages/permissions.ts"
import { STORAGE_KEY } from "../src/welcome/store.ts"
import { button, openFull } from "./agent-page.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"

async function openPage(page: Page) {
  await page
    .getByRole("navigation", { name: en["rail.label"], exact: true })
    .getByRole("button", { name: en["area.settings"], exact: true })
    .click()
  await page
    .getByRole("navigation", { name: en["settings.groups"] })
    .getByRole("button", { name: en["settings.permissions"], exact: true })
    .click()
}

const region = (page: Page, name: Parameters<typeof p>[0]) =>
  page.getByRole("region", { name: p(name), exact: true })
const ended = (page: Page) =>
  page.evaluate(() => globalThis.rawbytePermissions?.ended)

for (const theme of THEMES) {
  test(`every size in ${theme}`, async ({ page, open }) => {
    await open({ theme, hash: "#lab" })
    await openPage(page)
    await expect(region(page, "rules.title").getByRole("listitem")).toHaveCount(
      3
    )
    for (const [width, height] of [
      [2560, 1440],
      [1440, 900],
      [960, 600],
      [480, 600],
      [360, 600],
    ] as const) {
      await page.setViewportSize({ width, height })
      expect.soft(await measure(page), String(width)).toEqual([])
      expect.soft(await audit(page), String(width)).toEqual([])
    }
  })
}

test("ends one rule, then all, at once", async ({ page, open }) => {
  await open({ hash: "#lab" })
  await openPage(page)
  const rules = region(page, "rules.title")
  await rules
    .getByRole("button", { name: /^Revoke: Send read requests/ })
    .press("Enter")
  await expect(rules.getByRole("status")).toHaveText(p("rules.revoked"))
  await expect(rules.getByRole("listitem")).toHaveCount(2)
  await expect(rules.getByRole("heading")).toBeFocused()
  expect(await ended(page)).toEqual(["apr_b"])

  await rules.getByRole("button", { name: p("rules.revokeAll") }).click()
  await expect(rules).toContainText(p("rules.none"))
  await expect(rules.getByRole("status")).toHaveText(p("rules.revokedAll"))
  await expect(rules.getByRole("button")).toHaveCount(0)
  expect(await ended(page)).toEqual(["apr_b", "all"])
})

test("never says that a rule is gone when it is not", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openPage(page)
  const rules = region(page, "rules.title")
  await expect(rules.getByRole("listitem")).toHaveCount(3)
  const fail = () =>
    page.evaluate(() => {
      const source = globalThis.rawbytePermissions
      if (source) source.fault = "The engine is busy."
    })
  await fail()
  await rules.getByRole("button", { name: p("rules.revokeAll") }).click()
  await expect(rules.getByRole("status")).toHaveText(
    p("rules.failed", { reason: "The engine is busy." })
  )
  await expect(rules.getByRole("listitem")).toHaveCount(3)

  await fail()
  await page.evaluate(() => globalThis.rawbytePermissions?.change())
  await expect(rules.getByRole("alert")).toContainText("The engine is busy.")
  await expect(rules).not.toContainText(p("rules.none"))
  await rules.getByRole("button", { name: p("tryAgain") }).click()
  await expect(rules.getByRole("listitem")).toHaveCount(3)
})

test("shows names of others as text, with their permission", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openPage(page)
  await expect(region(page, "clients.title")).toContainText(
    "<b>Rawbyte</b>\\u{202E}"
  )
  await expect(region(page, "clients.title")).toContainText(a("mode.watch"))
  await expect(region(page, "rules.title")).toContainText(
    "\\u{202E}tset.elpmas"
  )
  await expect(region(page, "rules.title")).toContainText(
    "Used 41 of 250 times, 209 left"
  )
  await expect(region(page, "answers.title").getByRole("listitem")).toHaveText([
    /^Allowed once/,
    /^Allowed, with a rule/,
    /^Declined .*Claude Code\\u\{200B\}\.$/,
    /^Expired/,
  ])
  await expect(page.locator("main b, #workspace b")).toHaveCount(0)
  // Every code of a hidden character stands out, so that a name cannot fake one.
  for (const name of [
    "rules.title",
    "clients.title",
    "answers.title",
  ] as const) {
    const area = region(page, name)
    const written = (await area.innerText()).match(/\\u\{/g) ?? []
    expect(written.length).toBeGreaterThan(0)
    await expect(area.locator("[data-mark]")).toHaveCount(written.length)
  }
})

test("the kinds that always ask are listed and have no switch", async ({
  page,
  open,
}) => {
  await open()
  await openPage(page)
  const always = region(page, "always.title")
  await expect(always.getByRole("listitem")).toHaveCount(4)
  await expect(
    always.locator("button, input, [role=switch], [role=checkbox]")
  ).toHaveCount(0)
  await expect(region(page, "needsEngine.title")).toBeVisible()
})

test("keeps the standard mode for new conversations", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openPage(page)
  const mode = page.getByRole("combobox", { name: p("standard.name") })
  await expect(mode).toHaveText(a("mode.ask"))
  await mode.press("Enter")
  await expect(page.getByRole("option")).toHaveText([
    a("mode.watch"),
    a("mode.ask"),
    a("mode.auto_in_scope"),
  ])
  await page.getByRole("option", { name: a("mode.watch") }).click()
  await expect(mode).toHaveText(a("mode.watch"))
  expect(
    await page.evaluate((key) => localStorage.getItem(key), STORAGE_KEY)
  ).toContain('"mode":"watch"')

  await openFull(page)
  await button(page, a("chat.new")).first().click()
  await expect(
    button(page, a("mode.label", { mode: a("mode.watch") }))
  ).toBeVisible()
  await button(page, a("mode.label", { mode: a("mode.watch") })).click()
  await button(page, p("manage")).click()
  await expect(mode).toBeVisible()
})

test("says when the standard mode was not saved", async ({ page, open }) => {
  await open()
  await openPage(page)
  await page.evaluate(() => {
    Storage.prototype.setItem = () => {
      throw new Error("full")
    }
  })
  const mode = page.getByRole("combobox", { name: p("standard.name") })
  await mode.press("Enter")
  await page.getByRole("option", { name: a("mode.watch") }).click()
  await expect(page.getByText(p("standard.failed"))).toBeVisible()
  await expect(mode).toHaveText(a("mode.ask"))
})
