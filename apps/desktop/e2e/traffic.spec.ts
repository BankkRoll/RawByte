import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"
import {
  arrive,
  copied,
  grid,
  openView,
  pane,
  rowAt,
  rowWith,
  selected,
  text,
  viewer,
} from "./traffic-page.ts"

const WIDTHS = [360, 640, 960, 1024, 1440, 1920, 2560] as const

const shoot = async (page: Page, name: string) => {
  if (!process.env.RAWBYTE_SHOTS) return
  await page.screenshot({
    path: `${process.env.RAWBYTE_SHOTS}/traffic/${name}.png`,
  })
}

for (const theme of THEMES) {
  test(`fits every width in ${theme}`, async ({ page, open }) => {
    await open({ theme, hash: "#lab" })
    await expect(rowAt(page, 0)).toBeVisible()
    await rowAt(page, 0).click()
    await expect(viewer(pane(page, "response"))).toContainText("201 Created")
    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: 900 })
      await expect(rowAt(page, 0)).toBeVisible()
      const label = `${width} in ${theme}`
      expect.soft(await measure(page), label).toEqual([])
      if ([360, 1024, 1920].includes(width)) {
        expect.soft(await audit(page), `${label} axe`).toEqual([])
        await shoot(page, `${theme}-${width}`)
      }
    }
  })

  test(`every view and dialog is accessible in ${theme}`, async ({
    page,
    open,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await open({ theme, hash: "#lab" })
    await expect(rowAt(page, 0)).toBeVisible()
    const response = pane(page, "response")
    const check = async (name: string) => {
      expect.soft(await measure(page), name).toEqual([])
      const problems = await audit(page)
      // An open menu keeps the focus, so nothing in the hidden page behind it can be reached.
      const known = name === "menu" ? "aria-hidden-focus: .h-dvh " : null
      expect
        .soft(
          problems.filter((line) => !known || !line.startsWith(known)),
          name
        )
        .toEqual([])
      await shoot(page, `${theme}-${name}`)
    }
    await rowWith(page, "/signin").click()
    await openView(response, "message.tree")
    await expect(response.getByRole("tree")).toBeVisible()
    await check("tree")
    await openView(response, "message.rendered")
    await expect(response).toContainText(en["message.renderedNotice"])
    await check("rendered")
    await openView(response, "message.hex")
    await page.keyboard.press("Control+f")
    await page.keyboard.type("html")
    await expect(response).toContainText("1 of ")
    await check("find-in-hex")
    await page.getByRole("tab", { name: en["inspector.details"] }).click()
    await expect(page.getByText(en["details.cipher"])).toBeVisible()
    await check("details")
    await page.getByRole("tab", { name: en["inspector.notes"] }).click()
    await expect(page.getByText(en["notes.noComments"])).toBeVisible()
    await check("notes")

    await rowAt(page, 3).click({ modifiers: ["Shift"] })
    await rowAt(page, 3).click({ button: "right" })
    await expect(page.getByRole("menu")).toBeVisible()
    await check("menu")
    for (const [action, name] of [
      ["traffic.tag", "tags"],
      ["traffic.color", "color"],
      ["traffic.comment", "comment"],
      ["traffic.export", "export"],
    ] as const) {
      if (!(await page.getByRole("menu").isVisible())) {
        await rowAt(page, 3).click({ button: "right" })
      }
      await page.getByRole("menuitem", { name: en[`action.${action}`] }).click()
      await expect(page.getByRole("dialog")).toBeVisible()
      await check(name)
      await page.keyboard.press("Escape")
    }
    await page
      .getByRole("button", { name: en["action.traffic.columns"], exact: true })
      .click()
    await check("columns")
    await page.keyboard.press("Escape")
    await page.keyboard.press("/")
    await page.keyboard.type("hst:api")
    await expect(page.locator("[data-problem]")).toHaveText("hst")
    await check("query-problem")
  })
}

test("the real app never shows sample traffic", async ({ page, open }) => {
  await open()
  await expect(page.getByText(en["empty.trafficTable"])).toBeVisible()
  await expect(grid(page)).toHaveCount(0)
  expect(await page.evaluate(() => globalThis.rawbyteLab)).toBeUndefined()
})

test("only the rows on screen are in the page, up to the last one", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await expect(grid(page)).toHaveAttribute("aria-rowcount", "1000001")
  await rowAt(page, 0).click()
  await page.keyboard.press("End")
  await expect(rowAt(page, 999_999)).toHaveAttribute("aria-selected", "true")
  await expect(rowAt(page, 999_999)).toBeInViewport()
  expect(await grid(page).getByRole("row").count()).toBeLessThan(80)
  await page.keyboard.press("PageUp")
  await page.keyboard.press("ArrowUp")
  await expect(selected(page)).toBeInViewport()
  await page.keyboard.press("Home")
  await expect(rowAt(page, 0)).toBeInViewport({ ratio: 1 })
})

test("the keyboard selects ranges and single rows", async ({ page, open }) => {
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await rowAt(page, 2).click()
  await page.keyboard.press("Shift+ArrowDown")
  await page.keyboard.press("Shift+ArrowDown")
  await expect(selected(page)).toHaveCount(3)
  await page.keyboard.press("Shift+ArrowUp")
  await expect(selected(page)).toHaveCount(2)
  await page.keyboard.press("Space")
  await expect(selected(page)).toHaveCount(1)
  await page.keyboard.press("Control+a")
  await expect(
    page.getByText(text("traffic.selected", { count: "10,000" }))
  ).toBeVisible()
  await expect(
    page.getByText(text("traffic.selectionLimit", { count: "10,000" }))
  ).toBeVisible()
})

test("a selection stays on its request when rows arrive or the order changes", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?rows=1000" })
  await expect(rowAt(page, 0)).toBeVisible()
  const row = rowWith(page, "/app.json")
  await row.click()
  await expect(row).toHaveAttribute("aria-rowindex", "8")
  await arrive(page, 3)
  await expect(row).toHaveAttribute("aria-rowindex", "11")
  await expect(selected(page)).toContainText("/app.json")
  await grid(page).getByRole("button", { name: en["column.time"] }).click()
  await grid(page).getByRole("button", { name: en["column.time"] }).click()
  await expect(rowAt(page, 0)).toContainText(":00.137")
  await expect(
    page.getByText(en["traffic.selectedOne"], { exact: true })
  ).toBeVisible()
  await page.keyboard.press("End")
  await grid(page).getByRole("button", { name: en["column.time"] }).click()
  await expect(selected(page)).toContainText("/app.json")
})

test("new rows wait while the person reads further down", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await grid(page).hover()
  await page.mouse.wheel(0, 2_800)
  await expect(rowAt(page, 110)).toBeInViewport()
  const before = {
    text: await rowAt(page, 110).innerText(),
    box: await rowAt(page, 110).boundingBox(),
  }
  await arrive(page, 7)
  const button = page.getByTestId("new-requests")
  await expect(button).toHaveText(text("traffic.new", { count: "7" }))
  expect(await rowAt(page, 110).innerText()).toBe(before.text)
  expect(await rowAt(page, 110).boundingBox()).toEqual(before.box)
  await button.click()
  await expect(button).toHaveCount(0)
  await expect(rowAt(page, 0)).toBeInViewport()
  await expect(grid(page)).toHaveAttribute("aria-rowcount", "1000008")

  await page
    .getByRole("button", { name: en["traffic.live"], exact: true })
    .click()
  await arrive(page, 2)
  await expect(button).toHaveText(text("traffic.new", { count: "2" }))
  await page
    .getByRole("button", { name: en["traffic.paused"], exact: true })
    .click()
  await expect(button).toHaveCount(0)
})

test("the source sorts, and the header says how", async ({ page, open }) => {
  await open({ hash: "#lab?rows=5000" })
  await expect(rowAt(page, 0)).toBeVisible()
  const header = grid(page).getByRole("columnheader", {
    name: en["column.status"],
  })
  await header.getByRole("button").click()
  await expect(header).toHaveAttribute("aria-sort", "descending")
  await expect(rowAt(page, 0)).toContainText("500")
  await header.getByRole("button").click()
  await expect(header).toHaveAttribute("aria-sort", "ascending")
  await header.getByRole("button").click()
  await expect(header).toHaveAttribute("aria-sort", "none")
})

test("columns can be resized, moved, hidden and added", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1920, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  const header = (name: string) =>
    grid(page).getByRole("columnheader", { name, exact: true })
  const host = header(en["column.host"])
  const width = async () => (await host.boundingBox())?.width ?? 0
  const before = await width()
  await host.getByRole("button").focus()
  await page.keyboard.press("Shift+ArrowRight")
  await expect.poll(width).toBe(before + 16)
  const handle = await host.locator("[data-resize]").boundingBox()
  if (!handle) throw new Error("no handle")
  await page.mouse.move(handle.x + 3, handle.y + 5)
  await page.mouse.down()
  await page.mouse.move(handle.x + 53, handle.y + 5)
  await page.mouse.up()
  await expect.poll(width).toBe(before + 66)

  await host.getByRole("button").focus()
  await page.keyboard.press("Alt+ArrowRight")
  await expect(host).toHaveAttribute("aria-colindex", "5")
  await expect(host.getByRole("button")).toBeFocused()

  await page
    .getByRole("button", { name: en["action.traffic.columns"], exact: true })
    .click()
  await page
    .getByRole("checkbox", {
      name: text("columns.show", { name: en["column.time"] }),
    })
    .click()
  const field = page.getByLabel(en["columns.headerName"])
  await field.fill("bad name")
  await field.press("Enter")
  await expect(page.getByText(en["columns.invalidName"])).toBeVisible()
  // Escape closes the list and leaves the dialog open.
  const side = page.getByRole("combobox", { name: en["columns.headerSide"] })
  await side.focus()
  await page.keyboard.press("Enter")
  await expect(page.getByRole("listbox")).toBeVisible()
  await page.keyboard.press("Escape")
  await expect(page.getByRole("listbox")).toHaveCount(0)
  await expect(page.getByRole("dialog")).toBeVisible()
  await expect(side).toBeFocused()
  const choose = async (
    key: "ArrowUp" | "ArrowDown",
    from: string,
    to: string
  ) => {
    const option = (name: string) => page.getByRole("option", { name })
    await side.focus()
    await page.keyboard.press("Enter")
    await expect(option(from)).toBeFocused()
    await page.keyboard.press(key)
    await expect(option(to)).toBeFocused()
    await page.keyboard.press("Enter")
    await expect(side).toHaveText(to)
  }
  await choose("ArrowUp", en["columns.response"], en["columns.request"])
  await field.fill("User-Agent")
  await field.press("Enter")
  await choose("ArrowDown", en["columns.request"], en["columns.response"])
  await field.fill("Server")
  await field.press("Enter")
  await page.getByRole("button", { name: en["columns.done"] }).click()
  await expect(header(en["column.time"])).toHaveCount(0)
  await expect(header("Server")).toBeVisible()
  await expect(header("User-Agent")).toBeVisible()
  await expect(rowAt(page, 1)).toContainText("nginx")
})

test("a query is checked by the source and runs on Enter", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  const bar = page.getByRole("combobox", { name: en["query.label"] })
  await page.keyboard.press("/")
  await expect(bar).toBeFocused()
  await page.keyboard.type("ho")
  await expect(page.getByRole("option").first()).toContainText("host")
  await page.keyboard.press("Tab")
  await expect(bar).toHaveValue(/^host/)
  await bar.fill("hots:api")
  await bar.press("Enter")
  await expect(page.locator("[data-problem]")).toHaveText("hots")
  await expect(grid(page)).toHaveAttribute("aria-rowcount", "1000001")
  await page
    .getByRole("button", { name: text("query.useFix", { text: "host" }) })
    .click()
  await expect(bar).toHaveValue("host:api")
  await bar.press("Enter")
  await expect(rowAt(page, 0)).toContainText("api.shop.test")
  await expect(rowAt(page, 1)).toContainText("api.shop.test")
  await expect(page.getByTestId("traffic-count")).toContainText("More than")
  await bar.fill("host:nowhere")
  await bar.press("Enter")
  await page
    .getByRole("button", { name: en["state.clearFilters"] })
    .click({ timeout: 60_000 })
  await expect(grid(page)).toHaveAttribute("aria-rowcount", "1000001")
})

test("a bulk change shows its count and can be undone", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1920, height: 900 })
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  await rowAt(page, 20).click()
  await rowAt(page, 25).click({ modifiers: ["Shift"] })
  await rowAt(page, 22).click({ button: "right" })
  await page.getByRole("menuitem", { name: en["action.traffic.tag"] }).click()
  await expect(
    page.getByRole("dialog", { name: text("marks.tagsTitle", { count: "6" }) })
  ).toBeVisible()
  await page.getByLabel(en["marks.add"]).fill("auth, <b>idor</b>")
  await page.getByRole("button", { name: en["marks.apply"] }).click()
  const tagged = grid(page).getByText("<b>idor</b>")
  await expect(tagged).toHaveCount(6)
  await page.getByRole("button", { name: en["traffic.undo"] }).click()
  await expect(tagged).toHaveCount(0)
  await page.keyboard.press("Control+k")
  await page
    .getByPlaceholder(en["palette.placeholder"])
    .fill(en["action.project.redo"])
  await page.getByRole("option", { name: en["action.project.redo"] }).click()
  await expect(tagged).toHaveCount(6)
})

test("large bodies open at once and stay usable", async ({ page, open }) => {
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  const response = pane(page, "response")
  await rowWith(page, "orders.json").click()
  await expect(response).toContainText(text("message.cut", { size: "4.2 MB" }))
  await openView(response, "message.raw")
  await expect(viewer(response)).toContainText("HTTP/1.1 200 OK")
  expect(await response.locator("[data-row]").count()).toBeLessThan(120)
  await response.getByRole("button", { name: en["message.nextPart"] }).click()
  await expect(response).toContainText("Bytes 1,048,576 to 2,097,152")
  await page.keyboard.press("Control+f")
  await page.keyboard.type('"id":01500000')
  await expect(response).toContainText("1 of 1", { timeout: 20_000 })
  await expect(viewer(response)).toContainText('"id":01500000')

  await rowWith(page, "/one-line.txt").click()
  await expect(viewer(response)).toContainText("0123456789abcdef")
  expect(await response.locator("[data-row]").count()).toBeLessThan(120)
  await rowWith(page, "/many").click()
  await expect(viewer(response)).toContainText("X-Repeat: <b>value</b>")
  expect(await response.locator("[data-row]").count()).toBeLessThan(120)
})

test("copies exact bytes and safe commands", async ({
  page,
  open,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
  await open({ hash: "#lab" })
  await expect(rowAt(page, 0)).toBeVisible()
  const response = pane(page, "response")
  await rowWith(page, "/logo.png").click()
  await openView(response, "message.raw")
  const copy = async (form: "copyBody" | "copyBase64" | "copyHex") => {
    await response.getByRole("button", { name: /^Copy from/ }).click()
    await page
      .getByRole("menuitem", { name: en[`message.${form}`], exact: true })
      .click()
  }
  await copy("copyBody")
  await expect(page.getByText(en["message.notText"])).toBeVisible()
  await copy("copyHex")
  await expect
    .poll(() => copied(page))
    .toMatch(/^([0-9a-f]{2} ){4095}[0-9a-f]{2}$/)

  await rowWith(page, "/signin").click()
  await openView(response, "message.raw")
  await expect(viewer(response)).toContainText("<!doctype html>")
  await viewer(response).focus()
  await page.keyboard.press("Control+a")
  await page.keyboard.press("Control+c")
  await expect
    .poll(async () => (await copied(page)).includes("Sign in \u202Egpj.exe"))
    .toBe(true)

  await rowAt(page, 0).click({ button: "right" })
  await page
    .getByRole("menuitem", { name: en["action.traffic.copyCurlBash"] })
    .click()
  await expect
    .poll(() => copied(page))
    .toMatch(/^curl --globoff --path-as-is --request 'POST' --url 'https:/)
  expect(await copied(page)).toContain("it'\\''s 100% fine")
})
