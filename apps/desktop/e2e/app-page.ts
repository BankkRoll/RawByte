/**
 * What every test of the browser suite shares: opening the app in a chosen look, collecting
 * everything the page must never do, and measuring what is on screen.
 */
import AxeBuilder from "@axe-core/playwright"
import { test as base, expect, type Page } from "@playwright/test"

import type { Appearance } from "../src/platform/appearance.ts"
import {
  acceptance,
  NEW_STATE,
  type WelcomeState,
} from "../src/welcome/state.ts"
import { STORAGE_KEY } from "../src/welcome/store.ts"

/** The window widths where the frame changes, and the common sizes between them. */
export const WIDTHS = [960, 1050, 1200, 1440, 1920, 2560] as const

/** Both themes. */
export const THEMES = ["dark", "light"] as const

type Fixtures = {
  /** Problems seen so far. Every test fails if one is left at its end. */
  problems: string[]
  /** Opens the app or, with a hash, the gallery. With `isNew` as after an installation. */
  open: (
    options?: Partial<Appearance> & { hash?: string; isNew?: boolean }
  ) => Promise<void>
}

/** Stores a finished first start, so that the app opens at once. */
async function finishWelcome(page: Page): Promise<void> {
  const state: WelcomeState = {
    ...NEW_STATE,
    accepted: acceptance(new Date()),
    isFinished: true,
  }
  await page.addInitScript(([key, value]) => localStorage.setItem(key, value), [
    STORAGE_KEY,
    JSON.stringify(state),
  ] as const)
}

/** The Playwright test with the fixtures of this suite. */
export const test = base.extend<Fixtures>({
  problems: [
    async ({ page, baseURL }, provide) => {
      const problems: string[] = []
      page.on("console", (message) => {
        if (message.type() === "error" || message.type() === "warning") {
          problems.push(`console: ${message.text()}`)
        }
      })
      page.on("pageerror", (error) => problems.push(`error: ${error.message}`))
      page.on("popup", (popup) => problems.push(`popup: ${popup.url()}`))
      page.on("request", (request) => {
        const url = new URL(request.url())
        const isLocal = url.protocol === "data:" || url.protocol === "blob:"
        if (!isLocal && url.origin !== baseURL) {
          problems.push(`request: ${request.url()}`)
        }
      })
      page.on("response", (response) => {
        if (response.status() >= 400) {
          problems.push(`${response.status()}: ${response.url()}`)
        }
      })
      await page.addInitScript(() => {
        document.addEventListener("securitypolicyviolation", (event) =>
          reportError(
            new Error(`policy: ${event.effectiveDirective} ${event.blockedURI}`)
          )
        )
      })
      await provide(problems)
      expect(problems).toEqual([])
    },
    { auto: true },
  ],
  open: async ({ page }, provide) => {
    await provide(async ({ hash = "", isNew = false, ...appearance } = {}) => {
      await page.addInitScript((value) => {
        Object.defineProperty(globalThis, "__RAWBYTE_APPEARANCE__", { value })
      }, appearance)
      if (!isNew) await finishWelcome(page)
      await page.goto(`/${hash}`)
      await page.evaluate(() => document.fonts.ready)
    })
  },
})

/**
 * Lists every break of the visual rules that can be measured: rounded corners, sideways page
 * scroll, other fonts, controls that the window cuts off, and content above the start of a scroll area.
 */
export async function measure(page: Page): Promise<string[]> {
  const expected = page.viewportSize()?.width
  if (expected !== undefined) {
    await page.waitForFunction((width) => innerWidth === width, expected)
  }
  return page.evaluate(async () => {
    // Size observers run after the callbacks of a frame, so only a task after it sees what is drawn.
    for (let frame = 0; frame < 2; frame += 1) {
      await new Promise((resolve) =>
        requestAnimationFrame(() => setTimeout(resolve))
      )
    }
    const found = new Set<string>()
    const nameOf = (element: Element) =>
      `${element.tagName.toLowerCase()}[${element.getAttribute("data-slot") ?? element.getAttribute("aria-label") ?? (element.getAttribute("class") ?? "").slice(0, 60)}]`
    const root = document.documentElement
    if (
      root.scrollWidth > root.clientWidth ||
      document.body.scrollWidth > document.body.clientWidth
    ) {
      found.add(`page scrolls sideways: ${root.scrollWidth}`)
    }
    for (const element of document.querySelectorAll("body, body *")) {
      for (const part of [null, "::before", "::after"]) {
        const style = getComputedStyle(element, part)
        if (part !== null && style.content === "none") continue
        const radii = [
          style.borderTopLeftRadius,
          style.borderTopRightRadius,
          style.borderBottomLeftRadius,
          style.borderBottomRightRadius,
        ]
        if (radii.some((radius) => /[1-9]/.test(radius))) {
          found.add(`rounded: ${nameOf(element)}${part ?? ""} ${radii.join()}`)
        }
        if (!style.fontFamily.startsWith('"Geist Mono')) {
          found.add(`font: ${nameOf(element)} ${style.fontFamily}`)
        }
      }
      const start = element.firstElementChild?.getBoundingClientRect()
      if (
        start &&
        start.height > 0 &&
        element.scrollTop === 0 &&
        /auto|scroll/.test(getComputedStyle(element).overflowY) &&
        start.top < element.getBoundingClientRect().top - 1
      ) {
        found.add(`out of reach: the top of ${nameOf(element)}`)
      }
      if (
        element.matches("button, a, input, select, textarea, [role=tab]") &&
        element.checkVisibility({
          opacityProperty: true,
          visibilityProperty: true,
        })
      ) {
        const box = element.getBoundingClientRect()
        const isScrolled = (() => {
          for (
            let parent = element.parentElement;
            parent;
            parent = parent.parentElement
          ) {
            if (/auto|scroll/.test(getComputedStyle(parent).overflowX)) {
              return parent.scrollWidth > parent.clientWidth
            }
          }
          return false
        })()
        if (
          box.width > 1 &&
          !isScrolled &&
          (box.left < -0.5 || box.right > innerWidth + 0.5)
        ) {
          found.add(
            `cut off: ${nameOf(element)} ${box.left} to ${box.right} of ${innerWidth}`
          )
        }
      }
    }
    return [...found]
  })
}

/** What axe reports about correct code of the component libraries, by rule. */
const FALSE_ALARMS: Readonly<Record<string, RegExp>> = {
  // An open menu hides the page and keeps the focus, so nothing hidden can be reached. The second
  // selector is the element that hands the focus into an open navigation menu.
  "aria-hidden-focus": /^(#root|span:nth-child\(2\))$/,
  // The name of a day holds its number, as in "January 1st", which the rule does not recognize.
  "label-content-name-mismatch": /^button\[data-day=/,
}

/** Lists the accessibility problems that axe finds, with the elements that have them. */
export async function audit(page: Page): Promise<string[]> {
  const { violations } = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze()
  return violations.flatMap(({ id, nodes }) =>
    nodes
      .filter(({ target }) => !FALSE_ALARMS[id]?.test(target.join(" ")))
      .map(
        ({ target, failureSummary }) =>
          `${id}: ${target.join(" ")} ${failureSummary ?? ""}`
      )
  )
}

export { expect }
