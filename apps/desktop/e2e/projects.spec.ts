/** Creating, opening, closing and finding projects, by mouse and keyboard. */
import type { Page } from "@playwright/test"

import type { MemoryProjects } from "../src/gallery/projects/memory-projects.ts"
import { en } from "../src/messages/en.ts"
import { p } from "../src/messages/permissions.ts"
import { j, type ProjectTextKey } from "../src/messages/projects.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"

const rail = (page: Page) =>
  page.getByRole("navigation", { name: en["rail.label"], exact: true })
const menu = (page: Page) =>
  rail(page).getByRole("button", { name: /^Project: / })
const item = (page: Page, action: string) =>
  page.getByRole("menuitem", { name: action })
const list = (page: Page) =>
  page.getByRole("region", { name: en["pane.projectList"], exact: true })
const details = (page: Page) =>
  page.getByRole("region", { name: en["pane.projectSummary"], exact: true })
const row = (page: Page, name: string) =>
  list(page)
    .getByRole("listitem")
    .filter({ hasText: name })
    .getByRole("button")
    .first()
const act = (page: Page, key: ProjectTextKey) =>
  details(page).getByRole("button", { name: j(key), exact: true })
const view = (page: Page, key: ProjectTextKey) =>
  list(page).getByRole("radio", { name: j(key), exact: true })
const table = (page: Page) => page.getByRole("grid")
const notice = (page: Page) =>
  page.getByRole("region", { name: j("notice.label") })
const changes = (page: Page) =>
  page.evaluate(() => globalThis.rawbyteProjects?.changes)
const fail = (
  page: Page,
  call: Parameters<MemoryProjects["fail"]>[0],
  problem: Parameters<MemoryProjects["fail"]>[1]
) =>
  page.evaluate(
    ([name, value]) => globalThis.rawbyteProjects?.fail(name, value),
    [call, problem] as const
  )

async function openHome(page: Page) {
  await menu(page).click()
  await item(page, en["topBar.projectHome"]).click()
  await expect(list(page)).toBeVisible()
}

test("the first project, with the keyboard alone", async ({ page, open }) => {
  await open({ hash: "#lab?projects=0" })
  await expect(page.getByText(j("none.title"))).toBeVisible()
  await menu(page).focus()
  await expect(menu(page)).toHaveAccessibleName("Project: No project")
  await page.keyboard.press("Enter")
  await expect(item(page, en["action.project.import"])).toContainText(
    j("off.import")
  )
  await expect(item(page, en["action.project.import"])).toHaveAttribute(
    "aria-disabled",
    "true"
  )
  await expect(item(page, en["action.project.close"])).toContainText(
    j("off.noneOpen")
  )
  await item(page, en["action.project.new"]).press("Enter")

  const dialog = page.getByRole("dialog")
  const field = dialog.getByRole("textbox", { name: j("form.name") })
  await expect(field).toBeFocused()
  await page.keyboard.press("Enter")
  await expect(dialog.getByRole("alert")).toHaveText(j("form.missing"))
  await fail(page, "create", {
    reason: "The name cannot be used: it contains a control character.",
    next: "Choose another name.",
  })
  await page.keyboard.type("Shop")
  await page.keyboard.press("Enter")
  await expect(dialog.getByRole("alert")).toContainText("Choose another name.")
  await expect(field).toHaveValue("Shop")
  await expect(field).toBeFocused()
  await fail(page, "create", null)
  await page.keyboard.press("Enter")

  await expect(dialog).toBeHidden()
  await expect(menu(page)).toHaveAccessibleName("Project: Shop")
  await expect(table(page)).toBeVisible()
  await expect(page.locator("#workspace")).toBeFocused()
  expect(await changes(page)).toEqual(["create Shop", "open Shop"])
})

test("another project shows nothing of the one before", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?rows=500" })
  await expect(table(page)).toHaveAttribute("aria-rowcount", "501")
  await page
    .getByRole("combobox", { name: en["query.label"] })
    .fill("status:200")
  await page.keyboard.press("Enter")
  await table(page).getByRole("row").nth(2).click()
  await openHome(page)
  const release = await page.evaluateHandle(() =>
    globalThis.rawbyteProjects?.hold()
  )
  await list(page)
    .getByRole("button", { name: /^Open: Accounts/ })
    .click()
  await expect(list(page).getByRole("status")).toContainText("Opening Accounts")
  await expect(act(page, "do.close")).toBeDisabled()
  await release.evaluate((finish) => finish?.())

  await expect(table(page)).toHaveAttribute("aria-rowcount", "4")
  await expect(
    page.getByRole("combobox", { name: en["query.label"] })
  ).toHaveValue("")
  await expect(table(page).locator("[aria-selected=true]")).toHaveCount(0)
  // The hidden character in the name is written out wherever the name stands.
  await expect(menu(page)).toHaveAccessibleName(/202E/i)

  await menu(page).click()
  await item(page, en["action.project.close"]).click()
  await expect(page.getByText(j("none.title"))).toBeVisible()
  await expect(table(page)).toHaveCount(0)
  await expect(page.locator("#workspace")).toBeFocused()
})

test("the action search opens the list and finds a project", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?open=0" })
  await expect(page.getByText(j("none.title"))).toBeVisible()
  await page.keyboard.press("Control+k")
  await page.getByPlaceholder(en["palette.placeholder"]).fill("Open project")
  await page.keyboard.press("Enter")
  const search = list(page).getByRole("textbox", { name: j("search.label") })
  await expect(search).toBeFocused()
  await page.keyboard.type("shop")
  await expect(list(page).getByRole("listitem")).toHaveCount(1)
  await page.keyboard.press("Tab")
  await expect(row(page, "Sample shop")).toBeFocused()
  await page.keyboard.press("Tab")
  await page.keyboard.press("Enter")
  await expect(table(page)).toBeVisible()
  expect(await changes(page)).toEqual(["open Sample shop"])
})

test("Open project in the menu leads to the search field", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await menu(page).click()
  await item(page, en["action.project.open"]).click()
  await expect(
    list(page).getByRole("textbox", { name: j("search.label") })
  ).toBeFocused()
})

test("renames, copies, archives, deletes and brings back", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openHome(page)
  await expect(details(page)).toContainText("1,234")
  await act(page, "do.rename").click()
  const field = page.getByRole("textbox", { name: j("form.name") })
  await expect(field).toHaveValue("Sample shop")
  await field.fill("Big shop")
  await field.press("Enter")
  await expect(menu(page)).toHaveAccessibleName("Project: Big shop")

  await act(page, "do.duplicate").click()
  await field.press("Enter")
  await expect(row(page, "Big shop (copy)")).toBeVisible()

  await act(page, "do.archive").click()
  await expect(menu(page)).toHaveAccessibleName("Project: No project")
  await view(page, "view.archived").click()
  await row(page, "Big shop").click()
  await act(page, "do.unarchive").click()
  await view(page, "view.present").click()
  await row(page, "Big shop (copy)").click()
  await act(page, "do.remove").click()
  await view(page, "view.deleted").click()
  await row(page, "Big shop (copy)").click()
  await act(page, "do.restore").click()
  await expect(row(page, "Big shop (copy)")).toHaveCount(0)
  expect(await changes(page)).toEqual([
    "rename Big shop",
    "duplicate Big shop (copy)",
    "close Big shop",
    "archive Big shop",
    "unarchive Big shop",
    "remove Big shop (copy)",
    "restore Big shop (copy)",
  ])
})

test("deletes for good only after the name and a yes in the window", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openHome(page)
  await view(page, "view.deleted").click()
  const name = details(page).getByRole("textbox", { name: j("erase.name") })
  const erase = act(page, "erase.button")
  const question = page.locator("[data-slot=confirmation]")
  await expect(erase).toBeDisabled()
  await name.fill("Old")
  await erase.click()
  await expect(details(page).getByRole("status")).toContainText(
    "The name does not match"
  )
  await expect(question).toHaveCount(0)

  await name.fill("Old tests")
  await name.press("Enter")
  await expect(question).toContainText("Old tests")
  await expect(question).toContainText("cannot be undone")
  await expect(question.getByRole("button")).toHaveText([
    "Decline with a message",
    "Do not delete",
    "Delete",
  ])
  await expect(page.getByRole("alertdialog")).toHaveCount(0)
  await expect(page.getByRole("dialog")).toHaveCount(0)
  expect(await audit(page)).toEqual([])
  await page.keyboard.press("Escape")
  await expect(details(page).getByRole("status")).toHaveText(j("erase.denied"))
  await expect(details(page).getByRole("status")).toBeFocused()
  expect(await changes(page)).toEqual([])

  await name.press("Enter")
  const allow = question.getByRole("button", { name: "Delete", exact: true })
  await expect(allow).not.toHaveAttribute("aria-disabled")
  await allow.click()
  await expect(list(page).getByText(j("empty.deleted"))).toBeVisible()
  expect(await changes(page)).toEqual(["erase Old tests"])
})

test("says what went wrong and what can be done", async ({ page, open }) => {
  await open({ hash: "#lab?open=0" })
  await openHome(page)
  await fail(page, "open", {
    reason: "The project is open in another engine.",
    next: "Close the other Rawbyte that uses it, and then try again.",
  })
  await list(page).getByRole("button", { name: "Open: Sample shop" }).click()
  await expect(notice(page)).toContainText("Sample shop was not opened")
  await expect(notice(page)).toContainText("Close the other Rawbyte")
  expect(await audit(page)).toEqual([])
  await notice(page)
    .getByRole("button", { name: j("notice.dismiss") })
    .click()
  await expect(notice(page)).toHaveCount(0)

  await row(page, "From the new laptop").click()
  await expect(details(page)).toContainText("Update Rawbyte.")
  await row(page, "broken").click()
  await expect(details(page)).toContainText("The project is damaged")
  await expect(details(page).getByRole("button")).toHaveCount(0)

  await fail(page, "list", {
    reason: "A project file could not be read or written.",
    next: "Check that the disk is connected.",
  })
  await page.evaluate(() =>
    globalThis.rawbyteProjects?.tell({ kind: "changed" })
  )
  await expect(list(page).getByRole("status")).toContainText(
    "Check that the disk is connected."
  )
  await fail(page, "list", null)
  await list(page)
    .getByRole("button", { name: j("state.tryAgain") })
    .click()
  await expect(list(page).getByRole("status")).toBeEmpty()

  await page.evaluate(() =>
    globalThis.rawbyteProjects?.tell({
      kind: "offline",
      reason: "The engine does not start.",
    })
  )
  await expect(list(page).getByRole("status")).toContainText(
    "The engine does not start."
  )
  await expect(act(page, "do.open")).toHaveCount(0)
})

test("a folder that is gone and an engine that started again", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?rows=500" })
  await expect(table(page)).toBeVisible()
  await page.evaluate(() => globalThis.rawbyteProjects?.restart())
  await expect.poll(() => changes(page)).toEqual(["open Sample shop"])
  await expect(table(page)).toHaveAttribute("aria-rowcount", "501")
  await expect(notice(page)).toHaveCount(0)

  await page.evaluate(() => globalThis.rawbyteProjects?.loseFolder())
  await openHome(page)
  await expect(details(page)).toContainText(j("details.gone"))
  await expect(act(page, "do.rename")).toHaveCount(0)
  await act(page, "do.close").click()
  await expect(row(page, "Sample shop")).toHaveCount(0)

  await list(page)
    .getByRole("button", { name: /^Open: Accounts/ })
    .click()
  await expect(table(page)).toBeVisible()
  await fail(page, "open", { reason: "The project is damaged.", next: null })
  await page.evaluate(() => globalThis.rawbyteProjects?.restart())
  await expect(notice(page)).toContainText("The project is damaged.")
  await expect(page.getByText(j("none.title"))).toBeVisible()
})

test("Permissions needs a project and tells that the mode is unused", async ({
  page,
  open,
}) => {
  await open()
  await rail(page)
    .getByRole("button", { name: en["area.settings"], exact: true })
    .click()
  await page
    .getByRole("navigation", { name: en["settings.groups"] })
    .getByRole("button", { name: en["settings.permissions"], exact: true })
    .click()
  await expect(page.getByText(p("standard.unused"))).toBeVisible()
})

for (const theme of THEMES) {
  test(`every size in ${theme}`, async ({ page, open }) => {
    await open({ theme, hash: "#lab" })
    await openHome(page)
    await expect(details(page)).toContainText("1,234")
    const check = async (what: string) => {
      expect.soft(await measure(page), what).toEqual([])
      expect.soft(await audit(page), what).toEqual([])
    }
    for (const [width, height] of [
      [1920, 1080],
      [1440, 900],
      [960, 600],
      [360, 640],
    ] as const) {
      await page.setViewportSize({ width, height })
      await check(`${width}`)
    }
    // The panes are tabs here, and choosing a project shows its details.
    await row(page, "Accounts").click()
    await expect(act(page, "do.rename")).toBeVisible()
    await check("360 details")
    await act(page, "do.rename").click()
    await expect(page.getByRole("dialog")).toBeVisible()
    await check("360 dialog")
    await page.setViewportSize({ width: 1440, height: 900 })
    await check("1440 dialog")
    await page.keyboard.press("Escape")
    await view(page, "view.deleted").click()
    await check("1440 deleted")
  })

  test(`no projects in ${theme}`, async ({ page, open }) => {
    await open({ theme, hash: "#lab?projects=0" })
    for (const width of [1440, 360]) {
      await page.setViewportSize({ width, height: 700 })
      await expect(page.getByText(j("none.title"))).toBeVisible()
      expect.soft(await measure(page), `${width}`).toEqual([])
      expect.soft(await audit(page), `${width}`).toEqual([])
    }
    await page.setViewportSize({ width: 1440, height: 900 })
    await openHome(page)
    await expect(list(page).getByText(j("empty.presentText"))).toBeVisible()
    expect(await audit(page)).toEqual([])
  })
}
