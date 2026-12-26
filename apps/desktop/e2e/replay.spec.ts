/** Replay from the outside: every task of the screen, with the pointer and with the keyboard. */
import type { Page } from "@playwright/test"

import { d } from "../src/messages/decoder.ts"
import { en } from "../src/messages/en.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"
import {
  command,
  openReplay,
  openRequest,
  paneOf,
  pathField,
  r,
  rawField,
  received,
  requestPane,
  responsePane,
  result,
  sendAs,
  showRequestAs,
  stored,
  versionRow,
  writePath,
} from "./replay-page.ts"
import { rowAt } from "./traffic-page.ts"

const BIG = { width: 1600, height: 1000 }

async function start(
  page: Page,
  open: (options: { hash: string }) => Promise<void>,
  hash = "#lab",
  size = BIG
) {
  await page.setViewportSize(size)
  await open({ hash })
  await openReplay(page)
}

test("a request is changed, sent twice and compared", async ({
  page,
  open,
}) => {
  await start(page, open)
  await sendAs(page, 1)
  await writePath(page, "/v1/orders/missing")
  await sendAs(page, 2)
  await expect(result(page)).toContainText("404")
  await expect(result(page)).toContainText(
    r("response.status", { before: 200 })
  )
  await expect(versionRow(page, 2)).toContainText("path")

  await command(page, en["action.replay.compare"]).click()
  const dialog = page.getByRole("dialog")
  await expect(dialog).toContainText(r("compare.status"))
  const date = r("compare.ignore", {
    name: r("compare.responseHeader", { name: "Date" }),
  })
  await dialog.getByRole("button", { name: date }).click()
  await expect(dialog.getByRole("button", { name: date })).toHaveCount(0)
  await dialog
    .getByRole("tab", { name: r("compare.response"), exact: true })
    .click()
  await dialog.getByRole("tab", { name: d("compare.structure") }).click()
  await dialog
    .getByRole("button", { name: d("compare.ignorePlace", { path: "/time" }) })
    .click()
  await expect(dialog.locator("table")).not.toContainText("/time")
  await dialog
    .getByRole("button", { name: r("compare.close") })
    .first()
    .click()

  await command(page, en["action.replay.compare"]).click()
  await expect(
    page.getByRole("button", {
      name: r("compare.watch", { name: "json:/time" }),
    })
  ).toBeVisible()
  await expect(
    page.getByRole("button", {
      name: r("compare.watch", { name: "header:date" }),
    })
  ).toBeVisible()
})

test("raw and parsed show the same bytes, and nothing is repaired", async ({
  page,
  open,
}) => {
  await start(page, open)
  await writePath(page, "/a")
  await showRequestAs(page, "raw")
  await expect(rawField(page)).toHaveValue(/^GET \/a HTTP\/1\.1/)
  await requestPane(page)
    .getByRole("switch", { name: r("fixes.raw") })
    .click()
  await rawField(page).focus()
  await page.keyboard.press("Control+a")
  const exact = "GET /b HTTP/1.1\nHost: api.shop.test\r\nX: 1\r2\0\n\r\n{{no}}"
  await page.evaluate((text) => {
    const data = new DataTransfer()
    data.setData("text/plain", text)
    document.activeElement?.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: data,
        bubbles: true,
        cancelable: true,
      })
    )
  }, exact)
  await expect.poll(() => stored(page)).toBe(exact)
  await expect(requestPane(page)).toContainText(
    r("raw.ends", { crlf: 2, lf: 2, cr: 1 })
  )
  await showRequestAs(page, "fields")
  await expect(requestPane(page)).toContainText(r("problem.control"))
  await requestPane(page)
    .getByRole("button", { name: r("problem.toRaw") })
    .click()
  await expect(rawField(page)).toBeVisible()
  await sendAs(page, 1)
  expect(await received(page)).toEqual([exact])
})

test("bytes that are no text are edited as hex", async ({ page, open }) => {
  await start(page, open)
  await requestPane(page)
    .getByRole("switch", { name: r("fixes.raw") })
    .click()
  await showRequestAs(page, "raw")
  await requestPane(page)
    .getByRole("radio", { name: r("raw.hex") })
    .click()
  await page
    .getByRole("textbox", { name: r("raw.hexLabel") })
    .fill("47 45 54 0a ff 00 0d")
  await expect.poll(() => stored(page)).toBe("GET\n\u00ff\0\r")
  await requestPane(page)
    .getByRole("radio", { name: r("raw.text") })
    .click()
  await expect(requestPane(page)).toContainText(r("raw.notText"))
  await sendAs(page, 1)
  expect(await received(page)).toEqual(["GET\n\u00ff\0\r"])
})

test("each fix is shown and has its own switch", async ({ page, open }) => {
  await start(page, open)
  await openRequest(page, "/v1/orders,")
  const fix = r("fixes.adds", {
    name: r("fixes.content_length"),
    after: "26",
  })
  await expect(requestPane(page)).toContainText(fix)
  await showRequestAs(page, "preview")
  await expect(requestPane(page)).toContainText("Content-Length:·26")
  await requestPane(page)
    .getByRole("switch", { name: r("fixes.content_length") })
    .click()
  await expect(requestPane(page)).not.toContainText("Content-Length:·26")
  await sendAs(page, 1)
  expect((await received(page))[0]).not.toContain("Content-Length")
})

test("target, host header and TLS name can differ, and the gate looks at the target", async ({
  page,
  open,
}) => {
  await start(page, open)
  const target = page.getByRole("textbox", { name: r("bar.host") })
  await target.fill("cdn.shop.test")
  await page.keyboard.press("Tab")
  await expect(requestPane(page)).toContainText(r("names.differ"))
  await expect(requestPane(page)).toContainText(
    r("gate.allowed", { destination: "cdn.shop.test:443" })
  )
  await target.fill("evil.test")
  await page.keyboard.press("Tab")
  await expect(requestPane(page)).toContainText(
    r("gate.blocked", { destination: "evil.test:443" })
  )
  await expect(command(page, en["action.replay.send"])).toHaveAttribute(
    "aria-disabled",
    "true"
  )
  await page.keyboard.press("Control+Enter")
  await expect(page.locator("[data-sonner-toast]")).toContainText(
    "No rule includes this host."
  )
  expect(await received(page)).toEqual([])
})

test("a variable shows its label and never a value of a secret", async ({
  page,
  open,
}) => {
  await start(page, open)
  await showRequestAs(page, "preview")
  await expect(requestPane(page)).toContainText("GET·/v1/orders/1042·HTTP/1.1")
  await expect(requestPane(page)).toContainText("Bearer·{{admin.token}}")
  await sendAs(page, 1)
  await responsePane(page)
    .getByRole("tab", { name: r("response.request") })
    .click()
  await expect(responsePane(page)).toContainText("Bearer {{admin.token}}")

  await showRequestAs(page, "fields")
  await pathField(page).fill("/x/")
  await requestPane(page)
    .getByRole("button", { name: r("variables.insert") })
    .click()
  await page.getByRole("option", { name: /^order\.id/ }).click()
  await expect(pathField(page)).toHaveValue("/x/{{order.id}}")
  await pathField(page).fill("/{{nobody.id}}")
  await expect(command(page, en["action.replay.send"])).toHaveAttribute(
    "aria-disabled",
    "true"
  )
  expect(await received(page)).toHaveLength(1)
})

test("a send can be cancelled, and the ending says what had left", async ({
  page,
  open,
}) => {
  await start(page, open)
  await writePath(page, "/slow")
  await command(page, en["action.replay.send"]).click()
  const progress = page.getByTestId("send-progress")
  await expect(progress).toContainText(/received [1-9]/)
  await command(page, en["action.replay.cancel"]).click()
  await expect(page.getByTestId("ending")).toContainText(
    r("response.cancelledTitle")
  )
  await expect(page.getByTestId("ending")).toContainText("left")
  await writePath(page, "/refused")
  await sendAs(page, 2)
  await expect(page.getByTestId("ending")).toContainText(r("sent.nothing"))
  await expect(page.getByTestId("ending")).toContainText(r("response.kept"))
  await writePath(page, "/drop")
  await sendAs(page, 3)
  await expect(page.getByTestId("ending")).toContainText("Between")
})

test("every followed redirect is checked and shown", async ({ page, open }) => {
  await start(page, open)
  await requestPane(page)
    .getByRole("combobox", { name: r("bar.redirects") })
    .click()
  await page
    .getByRole("option", { name: r("bar.redirectsMost", { count: 5 }) })
    .click()
  await writePath(page, "/redirect-out")
  await sendAs(page, 1)
  const hops = responsePane(page).getByRole("list", {
    name: r("response.hops"),
  })
  await expect(hops.getByRole("listitem")).toHaveCount(2)
  await expect(hops).toContainText(
    r("response.hopBlocked", { reason: "No rule includes this host." })
  )
  await writePath(page, "/redirect")
  await sendAs(page, 2)
  await expect(hops).toContainText("/v1/orders/7")
  await hops
    .getByRole("button", { name: r("response.hopOpen", { number: 1 }) })
    .click()
  await expect(responsePane(page)).toContainText("302")
})

test("a send that must ask asks inline, with Decline first", async ({
  page,
  open,
}) => {
  await start(page, open)
  const method = page.getByRole("textbox", { name: r("fields.method") })
  await method.fill("DELETE")
  await expect(requestPane(page).locator("[data-verdict=asks]")).toBeVisible()
  await command(page, en["action.replay.send"]).click()
  const decline = requestPane(page).getByRole("button", {
    name: "Decline",
    exact: true,
  })
  await expect(decline).toBeVisible()
  await expect(page.getByRole("dialog")).toHaveCount(0)
  await expect(page.getByRole("alertdialog")).toHaveCount(0)
  expect(await audit(page)).toEqual([])
  await decline.click()
  await expect(page.locator("[data-refusal=declined]")).toBeVisible()
  expect(await received(page)).toEqual([])
  await command(page, en["action.replay.send"]).click()
  await requestPane(page)
    .getByRole("button", { name: "Allow once", exact: true })
    .click()
  await expect(result(page)).toContainText("200")
})

test("an earlier version starts a branch, gets a name and is restored", async ({
  page,
  open,
}) => {
  await start(page, open)
  await sendAs(page, 1)
  await writePath(page, "/v1/orders/2")
  await sendAs(page, 2)
  await versionRow(page, 1).click()
  await expect(requestPane(page)).toContainText(
    r("request.versionShown", { number: 1 })
  )
  await sendAs(page, 3)
  await expect(versionRow(page, 3)).toHaveAttribute("aria-level", "2")
  await expect(versionRow(page, 3)).toContainText("Branch 2")

  await versionRow(page, 3)
    .getByRole("button", { name: r("versions.menu", { number: 3 }) })
    .click()
  await page.getByRole("menuitem", { name: r("versions.name") }).click()
  await page.keyboard.type("without token")
  await page.keyboard.press("Enter")
  await expect(versionRow(page, 3)).toContainText("without token")

  await requestPane(page)
    .getByRole("button", { name: r("request.toDraft") })
    .click()
  await expect(pathField(page)).toHaveValue("/v1/orders/2")
  await versionRow(page, 1).click()
  await command(page, en["action.replay.restore"]).click()
  await expect(pathField(page)).toHaveValue(
    "/{{base.version}}/orders/{{order.id}}"
  )
  await expect(requestPane(page)).not.toContainText(
    r("request.versionShown", { number: 1 })
  )
})

test("the list keeps names, colors, groups and order", async ({
  page,
  open,
}) => {
  await start(page, open)
  const list = paneOf(page, "replayTabs")
  await command(page, en["action.replay.new"]).click()
  await expect(list.locator("[aria-current]")).toContainText("api.shop.test")
  await list.locator("[aria-current]").press("F2")
  await page.keyboard.type("Mine")
  await page.keyboard.press("Enter")
  await expect(list.locator("[aria-current]")).toContainText("Mine")
  await list.locator("[aria-current]").press("Alt+ArrowUp")
  await expect(list.getByRole("status")).toContainText("Mine is now at place 4")
  await list
    .getByRole("button", { name: r("list.menu", { name: "Mine" }) })
    .click()
  await page.getByRole("menuitem", { name: r("list.close") }).click()
  await expect(list.locator("[data-item]", { hasText: "Mine" })).toHaveCount(0)
  await page.getByRole("button", { name: r("list.reopen") }).click()
  await expect(list.locator("[aria-current]")).toContainText("Mine")
})

test("a group shows order and count before it is sent", async ({
  page,
  open,
}) => {
  await start(page, open)
  await page
    .getByRole("button", {
      name: new RegExp(r("list.openGroup", { name: "Coupon race" })),
    })
    .click()
  const count = page.getByTestId("group-count")
  await expect(count).toContainText(r("group.requests", { count: 2 }))
  await expect(count).toContainText(r("group.counts"))
  expect(await received(page)).toEqual([])
  await page.getByRole("combobox", { name: r("group.order") }).click()
  await page.getByRole("option", { name: r("group.parallel") }).click()
  await page
    .getByRole("button", { name: r("group.down", { name: "Take the coupon" }) })
    .click()
  await expect(
    page.getByRole("list", { name: r("group.list") }).getByRole("listitem")
  ).toContainText(["Take it again", "Take the coupon"])
  await expect(count).toContainText(r("group.requests", { count: 2 }))
  expect(await audit(page)).toEqual([])
  await requestPane(page)
    .getByRole("button", { name: en["action.replay.groupSend"] })
    .click()
  await page
    .getByRole("button", {
      name: r("group.openResult", { name: "Take it again" }),
    })
    .click()
  await expect(result(page)).toContainText("200")
  expect(await received(page)).toHaveLength(2)
})

test("conversations show every message with time and direction", async ({
  page,
  open,
}) => {
  await start(page, open)
  await openRequest(page, "Live prices")
  await showRequestAs(page, "frames")
  await expect(
    page.getByRole("textbox", { name: r("frames.payload", { number: 1 }) })
  ).toHaveValue('{"subscribe":"prices"}')
  expect(await audit(page)).toEqual([])
  await sendAs(page, 1)
  await responsePane(page)
    .getByRole("tab", { name: r("response.frames") })
    .click()
  await expect(responsePane(page)).toContainText(r("frames.received"))
  await expect(responsePane(page)).toContainText(
    '{"seen":22,"note":"<b>\\u{202E}ko</b>"}'
  )
  expect(await audit(page)).toEqual([])
})

test("a conversation that cannot be sent says so and is kept", async ({
  page,
  open,
}) => {
  await start(page, open, "#lab?conversations=0")
  await openRequest(page, "Live prices")
  await showRequestAs(page, "frames")
  await expect(requestPane(page)).toContainText(r("frames.unavailable"))
})

test("a request comes from Traffic with its braces as text", async ({
  page,
  open,
}) => {
  await page.setViewportSize(BIG)
  await open({ hash: "#lab" })
  await rowAt(page, 0).click()
  await page.keyboard.press("Control+r")
  await expect(pathField(page)).toHaveValue(
    "/v1/orders?expand=items&expand=customer"
  )
  await expect(
    paneOf(page, "replayTabs").locator("[aria-current]")
  ).toContainText("/v1/orders")
})

test("a version is saved as evidence", async ({ page, open }) => {
  await start(page, open)
  await sendAs(page, 1)
  await page.keyboard.press("Control+e")
  const dialog = page.getByRole("dialog")
  await expect(dialog).toContainText(en["marks.pinTitleOne"])
  await dialog.getByRole("button", { name: en["marks.apply"] }).click()
  await expect(dialog).toHaveCount(0)
})

test("a draft of another window is never overwritten", async ({
  page,
  open,
}) => {
  await start(page, open)
  await page.evaluate(() =>
    globalThis.rawbyteReplay?.interfere("rtb_1", "GET /theirs HTTP/1.1\r\n\r\n")
  )
  await pathField(page).fill("/mine")
  await expect(requestPane(page)).toContainText(r("save.conflict"))
  expect(await stored(page)).toContain("/theirs")
  await page.getByRole("button", { name: r("save.takeOther") }).click()
  await expect(pathField(page)).toHaveValue("/theirs")
})

test("nothing of a request reaches the storage of the page", async ({
  page,
  open,
}) => {
  await start(page, open)
  await pathField(page).fill("/typed-secret-4711")
  await expect.poll(() => stored(page)).toContain("typed-secret-4711")
  await sendAs(page, 1)
  const kept = await page.evaluate(
    () =>
      JSON.stringify(localStorage) +
      JSON.stringify(sessionStorage) +
      location.href
  )
  expect(kept).not.toContain("4711")
})

test("content of a hostile server stays text", async ({ page, open }) => {
  await start(page, open)
  await writePath(page, "/hostile")
  await sendAs(page, 1)
  await command(page, en["action.replay.send"]).click()
  await expect(versionRow(page, 2)).toBeVisible()
  await expect(page).not.toHaveTitle("owned")
  await expect(responsePane(page).locator("img, script, iframe")).toHaveCount(0)
  await command(page, en["action.replay.compare"]).click()
  await expect(page.getByRole("dialog")).toBeVisible()
  await expect(page.getByRole("dialog").locator("img, script")).toHaveCount(0)
})

test("everything works with the keyboard alone", async ({ page, open }) => {
  await start(page, open)
  await pathField(page).focus()
  await page.keyboard.press("Control+a")
  await page.keyboard.type("/v1/orders/5")
  await page.keyboard.press("Control+Enter")
  await expect(result(page)).toContainText("200")
  await page.keyboard.press("Control+Enter")
  await expect(versionRow(page, 2)).toBeVisible()
  const tree = page.getByRole("tree")
  await tree.focus()
  await page.keyboard.press("Home")
  await page.keyboard.press("Space")
  await page.keyboard.press("ArrowDown")
  await page.keyboard.press("Space")
  await expect(page.locator("[data-marked]")).toHaveCount(2)
  await page.keyboard.press("Home")
  await page.keyboard.press("Enter")
  await expect(requestPane(page)).toContainText(
    r("request.versionShown", { number: 1 })
  )
})

test("a request can be changed and sent in a small window", async ({
  page,
  open,
}) => {
  await start(page, open, "#lab", { width: 360, height: 480 })
  const tab = (name: string) =>
    page.getByRole("tab", { name, exact: true }).first()
  const rawMode = requestPane(page).getByRole("switch", {
    name: r("fixes.raw"),
  })
  await expect(rawMode).not.toBeInViewport()
  await tab(r("request.fields")).hover()
  await page.mouse.wheel(0, 2_000)
  await expect(rawMode).toBeInViewport()
  await writePath(page, "/v1/orders/8")
  await showRequestAs(page, "raw")
  await rawField(page).click()
  await page.keyboard.press("Control+End")
  await page.keyboard.type("X")
  await requestPane(page)
    .getByRole("switch", { name: r("fixes.raw") })
    .click()
  await command(page, en["action.replay.send"]).click()
  await expect(tab(en["pane.replayResponse"])).toHaveAttribute(
    "aria-selected",
    "true"
  )
  await expect(result(page)).toContainText("200")
  await tab(en["pane.replayVersions"]).click()
  await versionRow(page, 1).click()
  await expect(tab(en["pane.replayResponse"])).toHaveAttribute(
    "aria-selected",
    "true"
  )
})

for (const theme of THEMES) {
  test(`the screen follows the rules in the ${theme} theme at every width`, async ({
    page,
    open,
  }) => {
    await page.setViewportSize(BIG)
    await open({ hash: "#lab", theme })
    await openReplay(page)
    await sendAs(page, 1)
    await writePath(page, "/v1/orders/missing")
    await sendAs(page, 2)
    expect(await audit(page)).toEqual([])
    for (const width of [360, 720, 960, 1200, 1440, 1920, 2560]) {
      await page.setViewportSize({ width, height: 900 })
      // The rail and the toolbar follow the width one after the other.
      await expect.poll(() => measure(page), String(width)).toEqual([])
      for (const view of ["fields", "raw", "preview"] as const) {
        const tab = page.getByRole("tab", {
          name: en["pane.replayRequest"],
          exact: true,
        })
        if (await tab.count()) await tab.click()
        await showRequestAs(page, view)
        await expect.poll(() => measure(page), `${width} ${view}`).toEqual([])
      }
    }
    await page.setViewportSize({ width: 360, height: 740 })
    expect(await audit(page)).toEqual([])
    // 200 percent of a window of 1280 by 800.
    await page.setViewportSize({ width: 640, height: 400 })
    expect(await measure(page)).toEqual([])
    await expect(command(page, en["action.replay.send"])).toBeVisible()
  })
}
