import { AxeBuilder } from "@axe-core/playwright"
import { expect, test, type Browser, type Page } from "@playwright/test"

import { BASE_PATH, SITE_URL } from "../site.config.ts"

const WIDTHS = [360, 390, 768, 1024, 1440, 1920, 2560]
/** The contrast check is slow, and colors change with the layout only between these. */
const CONTRAST_WIDTHS = [360, 1440]
/** Several workers share the pages, so the slowest test stays short. */
const PARTS = 4
const DOCS_PAGE = "docs/reference/query-language/"
const VERIFY_PAGE = "docs/start/verify-a-download/"

/** Records everything that a finished page must not do. */
function watch(page: Page): string[] {
  const problems: string[] = []
  page.on("console", (message) => {
    if (["error", "warning"].includes(message.type())) {
      problems.push(message.text())
    }
  })
  page.on("pageerror", (error) => problems.push(error.message))
  page.on("requestfailed", (request) =>
    problems.push(`failed: ${request.url()}`)
  )
  page.on("request", (request) => {
    const url = new URL(request.url())
    if (url.hostname !== "127.0.0.1" || !url.pathname.startsWith(BASE_PATH)) {
      problems.push(`outside the site: ${request.url()}`)
    }
  })
  return problems
}

async function readPaths(page: Page): Promise<string[]> {
  const sitemap = await page.request.get("sitemap.xml")
  const paths = [
    ...(await sitemap.text()).matchAll(/<loc>([^<]*)<\/loc>/g),
  ].map((match) => (match[1] ?? "").slice(SITE_URL.length))
  expect(paths.length).toBeGreaterThan(2)
  return [...paths, "404.html"]
}

/** Pictures below the visible part load late, so a page is complete only after a scroll. */
async function openFully(page: Page, path: string): Promise<void> {
  await page.goto(path)
  await page.evaluate(async () => {
    await document.fonts.ready
    for (const image of document.images) image.scrollIntoView()
  })
  await page.waitForLoadState("networkidle")
}

const findLayoutProblems = () => {
  const problems: string[] = []
  const extra = document.documentElement.scrollWidth - innerWidth
  if (extra > 0) problems.push(`scrolls sideways by ${extra}px`)
  for (const element of document.querySelectorAll("*")) {
    for (const part of [null, "::before", "::after"]) {
      const style = getComputedStyle(element, part)
      const corners = [
        style.borderTopLeftRadius,
        style.borderTopRightRadius,
        style.borderBottomLeftRadius,
        style.borderBottomRightRadius,
      ]
      if (corners.some((corner) => parseFloat(corner) > 0)) {
        problems.push(`round corner: ${element.tagName} ${element.className}`)
      }
    }
  }
  return problems
}

/**
 * Lists the pictures that do not appear within five seconds. After a change of the width the
 * browser may load another file, so the wait and the check have to be one step.
 */
const findMissingPictures = async () => {
  const isMissing = (image: HTMLImageElement) => {
    const source = image.parentElement?.querySelector("source")
    const chosen = source && matchMedia(source.media).matches ? source : image
    const { pathname } = new URL(image.currentSrc || image.src)
    // The file of the last width counts as loaded until the browser changes it.
    const isCurrent = (chosen.srcset || image.src).includes(pathname)
    return !isCurrent || image.naturalWidth === 0
  }
  const images = [...document.images].filter((image) => image.checkVisibility())
  for (const image of images) image.loading = "eager"
  const end = performance.now() + 5_000
  while (images.some(isMissing) && performance.now() < end) {
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
  return images.filter(isMissing).map(({ src }) => `no picture: ${src}`)
}

const newPage = async (browser: Browser, theme: string) => {
  const context = await browser.newContext({ reducedMotion: "reduce" })
  await context.addInitScript(
    (choice) => localStorage.setItem("theme", choice),
    theme
  )
  return context.newPage()
}

const PARTS_BY_THEME = ["dark", "light"].flatMap((theme) =>
  Array.from({ length: PARTS }, (_, part) => ({ theme, part }))
)

for (const { theme, part } of PARTS_BY_THEME) {
  test(`every page is correct at every width, ${theme}, part ${part + 1} of ${PARTS}`, async ({
    browser,
  }) => {
    const page = await newPage(browser, theme)
    const seen = watch(page)
    const problems: string[] = []
    const paths = await readPaths(page)
    for (const path of paths.filter((_, index) => index % PARTS === part)) {
      await page.setViewportSize({ width: 1440, height: 900 })
      await openFully(page, path)
      for (const width of WIDTHS) {
        await page.setViewportSize({ width, height: 900 })
        const found = [
          ...(await page.evaluate(findMissingPictures)),
          ...(await page.evaluate(findLayoutProblems)),
        ]
        problems.push(...found.map((text) => `${path} at ${width}: ${text}`))
        if (!CONTRAST_WIDTHS.includes(width)) continue
        const { violations } = await new AxeBuilder({ page })
          .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
          .analyze()
        problems.push(
          ...violations.flatMap(({ id, nodes }) =>
            nodes.map(({ html }) => `${path} at ${width}: ${id}: ${html}`)
          )
        )
      }
      problems.push(...seen.splice(0).map((text) => `${path}: ${text}`))
    }
    expect(problems).toEqual([])
    await page.context().close()
  })
}

test("every control can be reached and shows its focus", async ({ page }) => {
  for (const path of ["", DOCS_PAGE]) {
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 })
      await page.goto(path)
      const expected = await page.evaluate(() => {
        const controls = [
          ...document.querySelectorAll<HTMLElement>(
            "a[href], button, input, summary, [tabindex='0']"
          ),
        ].filter(
          // A list of tabs has one stop, and the arrow keys reach the others.
          (element) =>
            element.tabIndex >= 0 &&
            element.checkVisibility({ visibilityProperty: true })
        )
        return controls.filter(
          (element) => !(element instanceof HTMLInputElement) || element.checked
        ).length
      })
      for (let step = 0; step < expected; step += 1) {
        await page.keyboard.press("Tab")
        const state = await page.evaluate(() => {
          const element = document.activeElement
          if (!(element instanceof HTMLElement) || element === document.body) {
            return "nothing"
          }
          if (element.dataset.reached) return "again"
          element.dataset.reached = "yes"
          const outlined = [element, element.closest("label")].some(
            (target) =>
              target !== null &&
              getComputedStyle(target).outlineStyle !== "none" &&
              parseFloat(getComputedStyle(target).outlineWidth) >= 2
          )
          return outlined ? "ok" : `no outline: ${element.outerHTML}`
        })
        expect(state, `${path} at ${width}, step ${step}`).toBe("ok")
      }
    }
  }
})

test("the gate example is chosen with the arrow keys", async ({ page }) => {
  await page.goto("")
  await page.getByRole("radio", { name: /Excluded path/ }).focus()
  await expect(page.getByText("excluded by the rule")).toBeVisible()
  await page.keyboard.press("ArrowDown")
  await expect(page.getByText("is a cloud metadata address")).toBeVisible()
  await expect(page.getByText("excluded by the rule")).toBeHidden()
})

test("the search works by keyboard and without a connection", async ({
  page,
  context,
}) => {
  const problems = watch(page)
  await page.goto("")
  await page.keyboard.press("/")
  const field = page.getByRole("combobox")
  await expect(field).toBeFocused()
  await expect(page.getByRole("status")).toContainText("Type a word")
  await page.waitForLoadState("networkidle")

  await context.setOffline(true)
  await field.fill("query lang")
  const options = page.getByRole("option")
  await expect(options.first()).toHaveAttribute("aria-selected", "true")
  await page.keyboard.press("ArrowDown")
  await expect(options.nth(1)).toHaveAttribute("aria-selected", "true")
  await page.keyboard.press("ArrowUp")
  await field.fill("xyzzyqq")
  await expect(page.getByRole("status")).toContainText("Nothing matches")
  await page.keyboard.press("Escape")
  await expect(field).toBeHidden()

  await context.setOffline(false)
  await page.keyboard.press("Control+k")
  await field.fill("query language")
  await expect(options.first()).toContainText("Query language")
  const { violations } = await new AxeBuilder({ page })
    .include("#site-search")
    .analyze()
  expect(violations).toEqual([])
  await page.keyboard.press("Enter")
  await expect(page).toHaveURL(new RegExp(`${BASE_PATH}${DOCS_PAGE}`))
  expect(problems).toEqual([])
})

test("the theme is right before any file loads, and is kept", async ({
  page,
}) => {
  const root = page.locator("html")
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" })
  await page.goto("")
  await expect(root).toHaveClass(/dark/)

  await page.getByRole("radio", { name: "System" }).check()
  await expect(root).not.toHaveClass(/dark/)
  await page.emulateMedia({ colorScheme: "dark" })
  await expect(root).toHaveClass(/dark/)
  await page.getByRole("radio", { name: "Light" }).check()

  // With the script file blocked, only the inline script is left.
  await page.route("**/*.js", (route) => route.abort())
  await page.goto(DOCS_PAGE)
  await expect(root).not.toHaveClass(/dark/)
  const color = page.locator('meta[name="theme-color"]')
  await expect(color).toHaveAttribute(
    "content",
    (await color.getAttribute("data-light")) ?? "none"
  )
})

test("the sidebar shows the open page", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto("docs/project/faq/")
  const current = page.locator(".sidebar [aria-current]")
  await expect(current).toBeInViewport({ ratio: 1 })
  expect(await page.evaluate(() => scrollY)).toBe(0)
})

test("the legal pages can be found and read", async ({ page }) => {
  for (const [path, name] of [
    ["privacy/", "Privacy policy"],
    ["terms/", "Terms of service"],
  ] as const) {
    for (const start of ["", "docs/", DOCS_PAGE, "404.html"]) {
      await page.goto(start)
      const link = page.getByRole("contentinfo").getByRole("link", { name })
      await expect(link).toHaveAttribute("href", `${BASE_PATH}${path}`)
    }
    for (const width of [360, 1440]) {
      await page.setViewportSize({ width, height: 900 })
      await page.goto(path)
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name)
      await expect(page.locator("time")).toHaveAttribute(
        "datetime",
        /^\d{4}-\d\d-\d\d$/
      )
      if (width === 360) {
        await page.getByRole("button", { name: "On this page" }).click()
      }
      const contents = page.getByRole("navigation", { name: "On this page" })
      await expect(contents).toHaveCount(1)
      const last = contents.getByRole("link").last()
      // The contents of a small screen close after the click.
      const target = (await last.getAttribute("href")) ?? ""
      await last.click()
      await expect(page.locator(`[id="${target.slice(1)}"]`)).toBeInViewport()
    }
    await page.keyboard.press("/")
    await page.getByRole("combobox").fill(name)
    await expect(page.getByRole("option").first()).toContainText(name)
    await page.keyboard.press("Escape")
  }
})

test("the site stores only what the privacy policy names", async ({
  page,
  context,
}) => {
  await page.goto("")
  expect(await page.evaluate(() => localStorage.length)).toBe(0)
  await page.getByRole("radio", { name: "Light" }).check()
  await page.getByRole("button", { name: "Keyboard" }).click()
  await page.getByRole("checkbox", { name: /Use keys without/ }).uncheck()
  await page.keyboard.press("Escape")
  await page.goto(VERIFY_PAGE)
  await page.getByRole("tab", { name: "Linux" }).click()
  await page.goto("privacy/")
  const stored = await page.evaluate(() => [
    Object.entries(localStorage),
    Object.entries(sessionStorage),
  ])
  expect(stored.map((entries) => entries.sort())).toEqual([
    [
      ["single-keys", "off"],
      ["system", "linux"],
      ["theme", "light"],
    ],
    [["sidebar", "0"]],
  ])
  for (const key of stored.flat().map(([name]) => name)) {
    await expect(
      page.locator("main code").getByText(key, { exact: true })
    ).toBeVisible()
  }
  expect(await context.cookies()).toEqual([])
})

test("code can be copied", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
  await page.goto("docs/project/build-from-source/")
  const commands = page.locator(".code", { hasText: "cargo xtask setup" })
  await commands.getByRole("button", { name: "Copy", exact: true }).click()
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible()
  const copied = await page.evaluate(() => navigator.clipboard.readText())
  // Windows changes the line ends.
  expect(copied.replaceAll("\r\n", "\n")).toMatch(
    /^git clone \S+\ncd RawByte\ncargo xtask setup$/
  )
})

test("the content policy blocks scripts that are not ours", async ({
  page,
}) => {
  await page.goto("")
  const blocked = await page.evaluate(
    () =>
      new Promise<string>((resolve) => {
        document.addEventListener("securitypolicyviolation", (event) =>
          resolve(event.effectiveDirective)
        )
        const script = document.createElement("script")
        script.append("document.title = 'changed'")
        document.head.append(script)
      })
  )
  expect(blocked).toMatch(/script|trusted/)
  await expect(page).toHaveTitle(/^Rawbyte/)
})

test("nothing moves when less motion is wanted", async ({ page }) => {
  await page.goto("")
  const moving = await page.evaluate(
    () =>
      [...document.querySelectorAll("*")].filter((element) => {
        const style = getComputedStyle(element)
        return (
          parseFloat(style.transitionDuration) > 0 ||
          style.animationName !== "none"
        )
      }).length
  )
  expect(moving).toBe(0)
})

test("the site can be read without scripts", async ({ browser }) => {
  const context = await browser.newContext({ javaScriptEnabled: false })
  const page = await context.newPage()
  await page.setViewportSize({ width: 360, height: 800 })
  await page.goto("")
  await expect(page.getByText("excluded by the rule")).toBeVisible()
  await page.getByRole("radio", { name: /Traffic stopped/ }).check()
  await expect(page.getByText("target traffic is stopped")).toBeVisible()
  await expect(page.locator(".needs-script:visible")).toHaveCount(0)

  await page.goto(DOCS_PAGE)
  await page.getByRole("button", { name: "All pages" }).click()
  await page.getByRole("link", { name: "Transforms", exact: true }).click()
  await expect(page.getByRole("heading", { level: 1 })).toContainText(
    "Transforms"
  )

  await page.goto(VERIFY_PAGE)
  for (const command of ["Get-FileHash", "shasum", "sha256sum"]) {
    await expect(page.getByText(command)).toBeVisible()
  }
  await page.goto("docs/workbench/traffic/")
  const picture = page.locator("figure img:visible").first()
  const file = await page.request.get((await picture.getAttribute("src")) ?? "")
  expect(file.headers()["content-type"]).toBe("image/webp")
  await context.close()
})
