/** The proxy and intercept, with a made-up proxy that opens no connection. */
import type { Page } from "@playwright/test"

import { en } from "../src/messages/en.ts"
import { audit, expect, measure, test, THEMES } from "./app-page.ts"
import {
  arrive,
  breakCall,
  c,
  decisions,
  holds,
  notice,
  openIntercept,
  openProxySettings,
  queue,
} from "./capture-page.ts"
import { openView, pane, rowWith } from "./traffic-page.ts"

const SIZES = [
  [1920, 1080],
  [1200, 800],
  [960, 600],
  [480, 600],
] as const

const toolbar = (page: Page) =>
  page.getByRole("toolbar", { name: "Traffic actions" })
const editor = (page: Page) =>
  page.getByRole("textbox", { name: c("item.text") })
const stopButton = (page: Page) =>
  page
    .getByRole("banner")
    .getByRole("button", { name: en["action.scope.stopAll"] })

for (const theme of THEMES) {
  test(`every state and size in ${theme}`, async ({ page, open }) => {
    await open({ theme, hash: "#lab?proxy=1&rows=20" })
    await openIntercept(page)
    const check = async (name: string) => {
      for (const [width, height] of SIZES) {
        await page.setViewportSize({ width, height })
        expect.soft(await measure(page), `${name} ${width}`).toEqual([])
        expect.soft(await audit(page), `${name} ${width}`).toEqual([])
      }
      await page.setViewportSize({ width: 1440, height: 900 })
    }
    await check("free")
    await holds(page, "hold.requests").click()
    await check("nothing waits")
    await arrive(
      page,
      "hostile",
      "http2",
      "response",
      "message",
      "outside",
      "impatient"
    )
    await expect(queue(page).getByRole("option")).toHaveCount(6)
    await check("waiting")
    await holds(page, "hold.requests").click()
    await expect(
      page.getByRole("region", { name: c("closing.label") })
    ).toBeVisible()
    await check("closing")
    await page.keyboard.press("Escape")
    await openProxySettings(page)
    await page.evaluate(() =>
      globalThis.rawbyteCapture?.fail("shop.test\u202e", "<b>alert</b>")
    )
    await check("settings")
    await stopButton(page).click()
    await expect(
      page.getByRole("region", { name: c("stopped.label") })
    ).toBeVisible()
    await check("stopped")
  })
}

test("starts from the empty table, shows the address, and stops", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?rows=0" })
  await expect(page.getByText(c("empty.title"))).toBeVisible()
  await page.getByRole("button", { name: en["action.proxy.start"] }).click()
  await expect(
    page.getByText(c("empty.on", { address: "127.0.0.1:8080" }))
  ).toBeVisible()
  await page.evaluate(() => globalThis.rawbyteLab?.arrive(3))
  await expect(page.getByRole("grid").getByRole("row")).toHaveCount(4)

  await openProxySettings(page)
  await expect(page.getByTestId("proxy-address")).toHaveText("127.0.0.1:8080")
  await page.getByRole("button", { name: en["action.proxy.stop"] }).click()
  await expect(page.getByText(c("settings.off"))).toBeVisible()

  const port = page.getByRole("textbox", { name: c("settings.port") })
  await port.fill("70000")
  await port.press("Enter")
  await expect(page.getByText(c("settings.portWrong"))).toBeVisible()
  await port.fill("9001")
  await port.press("Enter")
  await expect(page.getByTestId("proxy-address")).toHaveText("127.0.0.1:9001")
})

test("says why the proxy did not start", async ({ page, open }) => {
  await open({ hash: "#lab?rows=0" })
  await breakCall(page, "start")
  await page.getByRole("button", { name: en["action.proxy.start"] }).click()
  await expect(page.getByText(c("failed.start"))).toBeVisible()
  await expect(page.getByText("The lab fails at start.")).toBeVisible()
})

test("holds a request, changes it by keyboard and sends it", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await page.keyboard.press("Control+Shift+I")
  await expect(holds(page, "hold.requests")).toBeChecked()
  await arrive(page, "request", "impatient", "response")
  await expect(page.getByTestId("rail-waiting")).toHaveText("3")
  await expect(queue(page)).toContainText("The browser gives up in about")

  await editor(page).press("Control+End")
  await page.keyboard.type("23")
  await expect(page.getByText(c("item.changed")).first()).toBeVisible()
  await page.getByRole("button", { name: c("item.fixLength") }).click()
  await expect(editor(page)).toHaveValue(/Content-Length: 14/)
  // Typing never decides: "f" and "d" are letters of the message.
  await editor(page).press("Control+End")
  await page.keyboard.type("fd")
  expect(await decisions(page)).toEqual([])
  await page.keyboard.press("Control+z")
  await page.keyboard.press("Control+z")

  await queue(page).focus()
  await page.keyboard.press("ArrowDown")
  await page.keyboard.press("ArrowUp")
  await page.keyboard.press("f")
  await expect(queue(page).getByRole("option")).toHaveCount(2)
  await page.keyboard.press("d")
  await expect(queue(page).getByRole("option")).toHaveCount(1)
  const [first, body, second] = (await decisions(page)) ?? []
  expect(first).toBe("edit 1")
  expect(body).toContain('Content-Length: 14\r\n\r\n{"amount":1}23')
  expect(second).toBe("drop 2")
})

test("answers in place of the server", async ({ page, open }) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await arrive(page, "http2")
  await expect(editor(page)).toHaveValue(/:path: \/cart/)
  await toolbar(page)
    .getByRole("button", { name: en["action.intercept.answer"], exact: true })
    .click()
  await expect(editor(page)).toHaveValue(/^:status: 200/)
  // The shared action must not send an answer that is not finished.
  await queue(page).focus()
  await page.keyboard.press("f")
  await expect(notice(page, c("off.answerOpen"))).toBeVisible()
  expect(await decisions(page)).toEqual([])
  await page.getByRole("button", { name: c("item.sendAnswer") }).click()
  await expect(page.getByText(c("queue.free")).first()).toBeVisible()
  expect((await decisions(page))?.[0]).toBe("answer 1")
})

test("does not decide about an item that nobody has seen", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await arrive(page, "request", "response")
  await expect(editor(page)).toHaveValue(/^POST/)
  await page.evaluate(() => globalThis.rawbyteCapture?.leave(1))
  await expect(page.getByText(c("item.lostTitle"))).toBeVisible()
  await queue(page).focus()
  await page.keyboard.press("f")
  expect(await decisions(page)).toEqual([])
  await expect(notice(page, c("off.chooseItem"))).toBeVisible()
})

test("asks what happens to items before it lets them go", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await holds(page, "hold.requests").click()
  await arrive(page, "request", "impatient")
  await expect(queue(page).getByRole("option")).toHaveCount(2)
  await page.keyboard.press("Control+Shift+I")
  const question = page.getByRole("region", { name: c("closing.label") })
  await expect(question).toContainText("2 waiting items")
  await expect(
    question.getByRole("button", { name: c("closing.keep") })
  ).toBeFocused()
  await page.keyboard.press("Escape")
  await expect(question).toHaveCount(0)
  await expect(holds(page, "hold.requests")).toBeChecked()

  await page.keyboard.press("Control+Shift+I")
  await question.getByRole("button", { name: c("closing.drop") }).click()
  await expect(holds(page, "hold.requests")).not.toBeChecked()
  expect(await decisions(page)).toEqual(["drop 1", "drop 2"])
})

test("keeps a decision that failed, and says why", async ({ page, open }) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await arrive(page, "request")
  await expect(editor(page)).toHaveValue(/^POST/)
  await breakCall(page, "decide")
  await toolbar(page)
    .getByRole("button", { name: en["action.intercept.drop"], exact: true })
    .click()
  await expect(page.getByText(c("failed.decide"))).toBeVisible()
  await expect(queue(page).getByRole("option")).toHaveCount(1)
})

test("shows text of a target only as text", async ({ page, open }) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openIntercept(page)
  await arrive(page, "hostile")
  const row = queue(page).getByRole("option")
  await expect(row).toContainText("<script>alert(1)</script>")
  await expect(row.locator("[data-mark]").first()).toBeVisible()
  await expect(page.locator("script", { hasText: "alert(1)" })).toHaveCount(0)
})

test("stops everything, and resumes only after a yes", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await expect(page.getByRole("banner")).toContainText("Proxy 8080")
  await stopButton(page).click()
  const strip = page.getByRole("region", { name: c("stopped.label") })
  await expect(strip).toContainText(c("stopped.closed", { count: 2 }))
  await expect(page.getByRole("banner")).toContainText(c("top.stopped"))

  const resume = strip.getByRole("button", { name: c("stopped.resume") })
  await resume.first().click()
  await strip.getByRole("button", { name: "Do not allow" }).click()
  await expect(strip).toContainText(c("stopped.denied"))
  await expect(resume).toBeFocused()

  await resume.click()
  await strip
    .locator("[data-slot=approval]")
    .getByRole("button", { name: "Resume" })
    .click()
  await expect(strip).toHaveCount(0)
  await expect(page.getByRole("banner")).toContainText(en["topBar.proxyOff"])
})

test("shows and replaces the certificate, never the key", async ({
  page,
  open,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openProxySettings(page)
  const section = page.getByRole("region", {
    name: c("authority.title"),
    exact: true,
  })
  await expect(section).toContainText("A7:A7")
  await section.getByRole("button", { name: c("authority.copy") }).click()
  const copied = await page.evaluate(() => navigator.clipboard.readText())
  expect(copied).toContain("BEGIN CERTIFICATE")

  await section.getByRole("button", { name: c("authority.replace") }).click()
  await expect(section.locator("[data-ready]")).toBeAttached()
  await section.getByRole("button", { name: "Replace it" }).click()
  await expect(section).toContainText("B7:B7")
  await expect(section).toContainText(c("authority.replaced"))
})

test("saves hosts that are not captured, or says what is wrong", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await openProxySettings(page)
  const hosts = page.getByRole("textbox", { name: c("pass.label") })
  await hosts.fill("pay.test\nnot a host")
  await page.getByRole("button", { name: c("pass.save") }).click()
  await expect(page.getByText('"not a host" is no host.')).toBeVisible()
  await expect(hosts).toHaveValue("pay.test\nnot a host")
  await hosts.fill("pay.test\n\n*.bank.test ")
  await page.getByRole("button", { name: c("pass.save") }).click()
  await expect(page.getByText(c("pass.saved"))).toBeVisible()
  await expect(hosts).toHaveValue("pay.test\n*.bank.test")
})

test("reads WebSocket messages and both versions of a request", async ({
  page,
  open,
}) => {
  await open({ hash: "#lab?proxy=1&rows=20" })
  await rowWith(page, "/socket").click()
  await page.getByRole("tab", { name: c("messages.tab") }).click()
  const messages = page.getByRole("region", { name: c("messages.label") })
  await expect(messages.getByRole("listitem")).toHaveCount(200)
  await expect(messages).toContainText(c("messages.partly"))
  await messages.getByRole("button", { name: c("messages.more") }).click()
  await expect(messages.getByRole("listitem")).toHaveCount(230)
  await expect(messages).toContainText(c("messages.closed"))

  await rowWith(page, "/v1/orders").first().click()
  await openView(pane(page, "request"), "message.raw")
  await expect(pane(page, "request")).not.toContainText("X-Changed")
  await page.getByRole("radio", { name: c("version.sent") }).click()
  await expect(page.locator("[data-side=sent]")).toContainText("X-Changed: yes")
})
