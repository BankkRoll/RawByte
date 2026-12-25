/** The development page on which a person looks at every question without a console. */
import { a } from "../src/messages/agent.ts"
import { button, card, openFull, settled, strike } from "./agent-page.ts"
import { audit, expect, measure, test } from "./app-page.ts"

test("a development page raises every sample question", async ({
  page,
  open,
}) => {
  await open({ hash: "#gallery" })
  await page.getByRole("link", { name: /button for each question/ }).click()
  await openFull(page)
  const bar = page.getByRole("toolbar", { name: "Sample questions" })
  for (const [name, text] of [
    ["Send a request", "Replay GET"],
    ["Change the scope", "Change the scope"],
    ["Hostile values", "Delete a note"],
    ["Very long change", "Host 480"],
  ] as const) {
    await bar.getByRole("button", { name }).click()
    await expect(card(page)).toContainText(text)
    expect(await measure(page), name).toEqual([])
    await settled(page)
    await strike(page, "Decline")
    await expect(card(page)).toHaveCount(0)
  }
  await bar.getByRole("button", { name: "Other conversation" }).click()
  await bar.getByRole("button", { name: "Outside tool" }).click()
  await expect(button(page, a("waiting.answer"))).toHaveCount(2)
  await bar.getByRole("button", { name: "Question", exact: true }).click()
  await expect(page.locator("[data-slot=question]")).toBeVisible()
  await button(page, a("question.skip")).click()
  await bar.getByRole("button", { name: "Plan" }).click()
  await expect(button(page, a("plan.approve"))).toBeVisible()
  expect(await audit(page)).toEqual([])
})
