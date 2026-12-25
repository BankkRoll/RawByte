/** The Decoder from the outside: every task of the screen, with the pointer and with the keyboard. */
import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"
import {
  add,
  choose,
  command,
  d,
  input,
  openDecoder,
  output,
  paste,
  step,
} from "./decoder-page.ts"
import { copied, openView, pane, rowAt, viewer } from "./traffic-page.ts"

const KEY = "correct horse battery"

test.beforeEach(async ({ context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
})

const names = (page: Page) =>
  page
    .locator("[data-step] [title]:not(button):not([role=region])")
    .allTextContents()

test("a chain is built, changed and undone", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("eyJhIjoxfQ==")
  await add(page, "base64_decode")
  await add(page, "json_format")
  await expect(output(page)).toContainText('"a": 1')
  await expect(step(page, 0)).toContainText('{"a":1}')

  await step(page, 1)
    .getByRole("switch", { name: d("steps.on", { name: "json format" }) })
    .click()
  await expect(output(page)).toContainText('{"a":1}')
  await choose(page, 0, d("steps.remove"))
  await expect(page.locator("[data-step]")).toHaveCount(1)
  await page.getByRole("button", { name: d("steps.undo") }).click()
  await page.getByRole("button", { name: d("steps.undo") }).click()
  await expect(output(page)).toContainText('"a": 1')
})

test("the failing step says why, and the last result stays", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("<b>no json</b>")
  await add(page, "reverse")
  await add(page, "json_format")
  await add(page, "reverse")
  await expect(step(page, 1)).toHaveAttribute("data-status", "failed")
  await expect(step(page, 1)).toContainText("the input is not valid JSON")
  await expect(step(page, 2)).toContainText(d("steps.waiting"))
  await expect(page.getByText(d("output.earlier"))).toBeVisible()
  await expect(output(page)).toContainText(">b/<nosj on>b<")
})

test("steps move by pointer and by keyboard", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("ab")
  for (const name of ["reverse", "hex_encode", "url_encode"]) {
    await add(page, name)
  }
  await expect(step(page, 2)).toHaveAttribute("data-status", "done")

  const handle = (index: number) => step(page, index).locator("[data-handle]")
  await handle(0).focus()
  await page.keyboard.press("ArrowDown")
  expect(await names(page)).toEqual(["hex encode", "reverse", "url encode"])
  await expect(handle(1)).toBeFocused()
  await expect(
    page.getByText(d("steps.moved", { name: "reverse", place: 2, count: 3 }))
  ).toBeAttached()
  await page.keyboard.press("ArrowDown")
  await page.keyboard.press("ArrowDown")
  await expect(handle(2)).toBeFocused()

  const [from, to] = [
    await handle(2).boundingBox(),
    await step(page, 0).boundingBox(),
  ]
  if (!from || !to) throw new Error("no place")
  await page.mouse.move(from.x + 5, from.y + 5)
  await page.mouse.down()
  await page.mouse.move(to.x + 10, to.y + 2, { steps: 5 })
  await page.mouse.up()
  expect(await names(page)).toEqual(["reverse", "hex encode", "url encode"])

  // Escape leaves the order as it was.
  await page.mouse.move(to.x + 10, to.y + 10)
  await page.mouse.down()
  await page.mouse.move(to.x + 10, to.y + 400, { steps: 5 })
  await page.keyboard.press("Escape")
  await page.mouse.up()
  expect(await names(page)).toEqual(["reverse", "hex encode", "url encode"])
})

test("everything works with the keyboard alone", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).focus()
  await page.keyboard.type("aGk=")
  const run = async (action: string) => {
    await page.keyboard.press("Control+k")
    await page.getByPlaceholder(en["palette.placeholder"]).fill(action)
    await page.keyboard.press("Enter")
  }
  await run(en["action.decoder.detect"])
  await expect(
    page.getByRole("heading", { name: d("guess.title") })
  ).toBeFocused()
  await command(page, en["action.decoder.addStep"]).focus()
  await page.keyboard.press("Enter")
  await page.keyboard.type("base64 decode")
  await page.keyboard.press("Enter")
  await expect(output(page)).toContainText("hi")

  await step(page, 0).getByRole("switch").focus()
  await page.keyboard.press("Space")
  await expect(step(page, 0)).toHaveAttribute("data-status", "off")
  await page.keyboard.press("Space")
  await page.keyboard.press("Tab")
  await page.keyboard.press("Enter")
  await page.keyboard.press("End")
  await page.keyboard.press("Enter")
  await expect(page.locator("[data-step]")).toHaveCount(0)
})

test("guesses say what they are and are never applied by themselves", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("1760000000")
  const guesses = page.getByRole("region", { name: d("guess.title") })
  await expect(guesses).toContainText(d("guess.medium"))
  await expect(guesses).toContainText("length of a Unix time")
  await expect(page.locator("[data-step]")).toHaveCount(0)
  await guesses
    .getByRole("button", { name: d("guess.add", { name: "unix to iso" }) })
    .click()
  await expect(step(page, 0)).toContainText(d("steps.guess"))
  await expect(output(page)).toContainText("2025-10-09")
})

test("outdated hashes are marked as tools for analysis", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await command(page, en["action.decoder.addStep"]).click()
  await page.getByPlaceholder(d("add.placeholder")).fill("sha1")
  await expect(page.getByRole("option", { name: "sha1" })).toContainText(
    d("steps.legacy")
  )
  await page.keyboard.press("Enter")
  await expect(step(page, 0)).toContainText(d("steps.legacy"))
})

test("carriage returns survive pasting, editing and copying", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).focus()
  await paste(page, "GET / HTTP/1.1\r\nHost: a\r\n\r\n")
  await page.keyboard.type("body")
  await add(page, "hex_encode")
  await expect(output(page)).toContainText("0d0a0d0a626f6479")
  await add(page, "hex_decode")
  await choose(page, 1, d("output.copyText"))
  await expect
    .poll(() => copied(page))
    .toBe("GET / HTTP/1.1\r\nHost: a\r\n\r\nbody")

  await input(page).focus()
  // Two transforms and then the typing are undone first.
  for (let count = 0; count < 3; count += 1) {
    await page.keyboard.press("Control+z")
  }
  await expect(input(page)).toHaveValue("GET / HTTP/1.1\nHost: a\n\n")
  await page.keyboard.press("Control+z")
  await expect(input(page)).toHaveValue("")
})

test("bytes that are no text are shown and copied as they are", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await page.getByRole("radio", { name: d("input.hex") }).click()
  const hex = page.getByRole("textbox", { name: d("input.hexLabel") })
  await hex.fill("61 ff 00 6")
  await expect(hex).toHaveAttribute("aria-invalid", "true")
  await expect(page.getByTestId("decoder-input-size")).toHaveText(
    d("input.empty")
  )
  await hex.fill("61 ff 00 62")
  await page
    .getByRole("radio", { name: d("input.text") })
    .first()
    .click()
  await expect(page.getByText(d("input.notText"))).toBeVisible()
  await expect(input(page)).toHaveCount(0)

  await add(page, "reverse")
  await expect(output(page)).toHaveAttribute("data-mode", "hex")
  await choose(page, 0, d("output.copyText"))
  await expect(page.getByText(en["traffic.copyFailed"])).toBeVisible()
  await choose(page, 0, d("output.copyBase64"))
  await expect.poll(() => copied(page)).toBe("YgD/YQ==")
  await choose(page, 0, d("output.copyHex"))
  await expect.poll(() => copied(page)).toBe("62 00 ff 61")
})

test("input and output change places when there is a way back", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("a b")
  await add(page, "url_encode")
  await command(page, en["action.decoder.swap"]).click()
  await expect(input(page)).toHaveValue("a%20b")
  await expect(output(page)).toContainText("a b")
  await add(page, "sha256")
  await expect(command(page, en["action.decoder.swap"])).toHaveAttribute(
    "aria-disabled",
    "true"
  )
})

test("a key is hidden, never stored and never shown", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("a")
  await add(page, "hmac_sha256")
  const key = step(page, 0).getByLabel("key", { exact: true })
  await expect(key).toHaveAttribute("type", "password")
  await key.fill(KEY)
  await expect(step(page, 0)).toHaveAttribute("data-status", "done")
  await add(page, "reverse")

  await command(page, en["action.decoder.save"]).click()
  await page.getByLabel(d("save.name")).fill("Signed")
  await page.getByRole("button", { name: d("save.save"), exact: true }).click()
  await expect(page.getByText(d("save.saved", { version: 1 }))).toBeVisible()

  const places = await page.evaluate(async () => {
    const databases = await indexedDB.databases()
    return {
      page: document.documentElement.outerHTML,
      storage: JSON.stringify([
        Object.entries(localStorage),
        Object.entries(sessionStorage),
      ]),
      databases: databases.length,
      cookies: document.cookie,
      title: document.title,
      stored: globalThis.rawbyteDecoder?.stored(),
      runs: globalThis.rawbyteDecoder?.runs.map(({ steps }) => steps).join(),
    }
  })
  expect(places.stored).toContain("hmac_sha256")
  expect(JSON.stringify(places)).not.toContain("horse")
  expect(places.databases).toBe(0)

  await choose(page, 0, d("steps.remove"))
  await page.getByRole("button", { name: d("steps.undo") }).click()
  await expect(step(page, 0)).toContainText(
    d("problem.keyMissing", { name: "key" })
  )
})

test("saving again keeps the earlier version", async ({ page, open }) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill("a")
  await add(page, "reverse")
  const save = async () => {
    await page
      .getByRole("button", { name: d("save.save"), exact: true })
      .click()
  }
  await command(page, en["action.decoder.save"]).click()
  await save()
  await expect(page.getByText(d("save.nameMissing"))).toBeVisible()
  await page.getByLabel(d("save.name")).fill("Mine")
  await save()
  await expect(page.getByRole("dialog")).toBeHidden()
  await add(page, "hex_encode")
  await expect(page.getByText(d("steps.changed"))).toBeVisible()
  await command(page, en["action.decoder.save"]).click()
  await save()
  await expect(page.getByRole("dialog")).toBeHidden()

  await command(page, en["action.decoder.openChain"]).click()
  await expect(page.getByRole("dialog")).toContainText(
    d("steps.version", { version: 2 })
  )
  await page
    .getByRole("button", {
      name: `${d("open.open")}, ${d("steps.version", { version: 1 })}`,
    })
    .click()
  await expect(page.locator("[data-step]")).toHaveCount(1)

  // Version 2 exists, so a change to version 1 must not replace it.
  await add(page, "url_encode")
  await command(page, en["action.decoder.save"]).click()
  await save()
  await expect(page.getByText("Version 2 was saved")).toBeVisible()
  await page.getByRole("button", { name: d("save.cancel") }).click()
  await expect(page.locator("[data-step]")).toHaveCount(2)
})

test("two values are compared as text, bytes and structure", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill('{"b":2,"a":[1,2]}')
  await add(page, "json_format")
  await command(page, en["action.decoder.compare"]).click()
  const dialog = page.getByRole("dialog")
  await expect(dialog.locator("[data-kind=removed]")).toHaveCount(1)
  await dialog.getByRole("tab", { name: d("compare.structure") }).click()
  await expect(dialog).toContainText(d("compare.structureSame"))

  await dialog.getByRole("combobox", { name: d("compare.second") }).focus()
  await page.keyboard.press("Enter")
  await page.keyboard.press("End")
  await expect(
    page.getByRole("option", { name: d("compare.other") })
  ).toBeFocused()
  await page.keyboard.press("Enter")
  await dialog.getByLabel(d("compare.otherLabel")).fill('{"a":[1,3],"b":2}')
  await expect(dialog.getByRole("row", { name: "/a/1 2 3" })).toBeVisible()
  await dialog.getByRole("tab", { name: d("compare.bytes") }).click()
  await expect(dialog.locator("[data-changed]").first()).toBeVisible()
  await page.keyboard.press("Escape")
  await expect(dialog).toBeHidden()
})

test("traffic uses the same comparison for its bodies", async ({
  page,
  open,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await rowAt(page, 0).click({ position: { x: 40, y: 8 } })
  await rowAt(page, 1).click({
    position: { x: 40, y: 8 },
    modifiers: ["Control"],
  })
  await page.keyboard.press("Control+k")
  await page
    .getByPlaceholder(en["palette.placeholder"])
    .fill(en["action.traffic.compare"])
  await page.keyboard.press("Enter")
  const dialog = page.getByRole("dialog")
  await dialog.getByRole("tab", { name: en["compare.responseBody"] }).click()
  await expect(
    dialog.getByRole("tab", { name: d("compare.structure") })
  ).toBeVisible()
  await expect(dialog.locator("[aria-busy]")).toHaveCount(0)
  expect(await audit(page)).toEqual([])
})

test("a selection in a message goes to the Decoder", async ({ page, open }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await open({ hash: "#lab" })
  await rowAt(page, 0).click({ position: { x: 40, y: 8 } })
  const request = pane(page, "request")
  await openView(request, "message.raw")
  const menu = () =>
    request
      .getByRole("button", {
        name: en["message.copy"].replace("{side}", "request"),
      })
      .click()
  const send = page.getByRole("menuitem", {
    name: en["action.message.toDecoder"],
  })
  await menu()
  await expect(send).toHaveAttribute("aria-disabled", "true")
  await page.keyboard.press("Escape")
  await viewer(request).focus()
  await page.keyboard.press("Shift+ArrowDown")
  await page.keyboard.press("Control+c")
  const line = await copied(page)
  expect(line).toMatch(/HTTP\/[\d.]+\r\n$/)
  await menu()
  await send.click()
  await expect(input(page)).toHaveValue(line.replaceAll("\r\n", "\n"))
  await add(page, "reverse")
  await add(page, "reverse")
  await choose(page, 1, d("output.copyText"))
  await expect.poll(() => copied(page)).toBe(line)
})

test("hostile input stays text", async ({ page, open }) => {
  await open({ hash: "#lab" })
  await openDecoder(page)
  await input(page).fill(
    "<img src=x onerror=alert(1)>\u202egpj.exe<script>alert(2)</script>"
  )
  await expect(page.getByText(d("input.hidden", { count: 1 }))).toBeVisible()
  await add(page, "reverse")
  await add(page, "reverse")
  await expect(output(page)).toContainText("\\u{202E}")
  await command(page, en["action.decoder.compare"]).click()
  const dialog = page.getByRole("dialog")
  await expect(dialog).toContainText(d("compare.equal"))
  await dialog.getByRole("combobox", { name: d("compare.second") }).click()
  await page.getByRole("option", { name: d("compare.other") }).click()
  // A line without a partner is drawn in another way than a changed one.
  await dialog.getByLabel(d("compare.otherLabel")).fill("first\nadded\u202e")
  await expect(
    dialog.locator("[data-kind=added]").filter({ hasText: "added\\u{202E}" })
  ).toHaveCount(1)
  expect(await page.locator("#root img, #root script").count()).toBe(0)
})

test("without an engine the screen says so and shows nothing else", async ({
  page,
  open,
}) => {
  await open()
  await page.keyboard.press("Control+k")
  await page
    .getByPlaceholder(en["palette.placeholder"])
    .fill(en["action.go.decoder"])
  await page.keyboard.press("Enter")
  await expect(page.getByText(en["empty.decoderInput"])).toBeVisible()
  await expect(input(page)).toHaveCount(0)
  await expect(command(page, en["action.decoder.addStep"])).toHaveAttribute(
    "aria-disabled",
    "true"
  )
})

test("an engine that fails, returns or takes no keys is explained", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?keys=0" })
  await openDecoder(page)
  await input(page).fill("a")
  await add(page, "hmac_sha256")
  await expect(step(page, 0)).toContainText(d("problem.keyRefused"))
  await expect(step(page, 0).getByLabel("key", { exact: true })).toBeDisabled()
  await choose(page, 0, d("steps.remove"))
  await add(page, "reverse")
  await expect(step(page, 0)).toHaveAttribute("data-status", "done")
  await page.evaluate(() => globalThis.rawbyteDecoder?.breakWith("It is gone."))
  await input(page).fill("ab")
  await expect(page.getByText("It is gone.")).toBeVisible()
  await page.evaluate(() => globalThis.rawbyteDecoder?.breakWith(null))
  await page.getByRole("button", { name: d("steps.retry") }).click()
  await expect(output(page)).toContainText("ba")
})

for (const theme of THEMES) {
  test(`every state fits and is accessible, ${theme}`, async ({
    page,
    open,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await open({ theme, hash: "#lab" })
    await openDecoder(page)
    expect(await audit(page), "empty").toEqual([])
    await input(page).fill('{"a":[1,2]}\r')
    for (const name of [
      "json_format",
      "sha1",
      "hmac_sha256",
      "trim",
      "repeat",
    ]) {
      await add(page, name)
    }
    await expect(step(page, 2)).toHaveAttribute("data-status", "blocked")
    for (const width of [360, 640, 960, 1200, 1440, 1920, 2560]) {
      await page.setViewportSize({ width, height: width === 360 ? 740 : 1000 })
      expect(await measure(page), String(width)).toEqual([])
      const tabs = page.getByRole("tab", {
        name: en["pane.decoderOutput"],
        exact: true,
      })
      if ((await tabs.count()) > 0) {
        for (const pane of ["Input", "Transforms", "Output"] as const) {
          await page.getByRole("tab", { name: pane, exact: true }).click()
          expect(await measure(page), `${width} ${pane}`).toEqual([])
          expect(await audit(page), `${width} ${pane}`).toEqual([])
        }
      } else expect(await audit(page), String(width)).toEqual([])
    }
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 800 })
      await page.keyboard.press("Control+k")
      await page
        .getByPlaceholder(en["palette.placeholder"])
        .fill(en["action.decoder.compare"])
      await page.keyboard.press("Enter")
      const dialog = page.getByRole("dialog")
      for (const view of ["lines", "bytes", "structure"] as const) {
        await dialog.getByRole("tab", { name: d(`compare.${view}`) }).click()
        await expect(dialog.locator("[aria-busy]")).toHaveCount(0)
        expect(await measure(page), `${width} ${view}`).toEqual([])
        expect(await audit(page), `${width} ${view}`).toEqual([])
      }
      await page.keyboard.press("Escape")
    }
  })
}
