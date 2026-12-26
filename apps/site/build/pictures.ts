/**
 * Takes the pictures of the app that the pages show. Run it with `pnpm pictures` after a change of
 * the interface, or with names to take only those: `pnpm pictures traffic decoder`.
 *
 * It opens the interface from `apps/desktop` with the sample data of its own test lab, whose
 * `show=1` stands for a normal session with a running engine.
 */

import { mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { chromium, type Locator, type Page } from "@playwright/test"
import { build, preview, type InlineConfig } from "vite"

import type { PictureSizes } from "../src/data/pictures.ts"

const SITE = join(import.meta.dirname, "..")
const DESKTOP = join(SITE, "../desktop")
const OUTPUT = join(SITE, "public/pictures")
const SIZES = join(SITE, "src/data/picture-sizes.json")
const BUILT = join(SITE, "node_modules/.cache/desktop")
const PORT = 5176
/** The pictures have twice as many pixels, so that text is sharp on dense screens. */
const SCALE = 2
const MOST_BYTES = 420_000
/** Width of the text on a phone. */
const PHONE_WIDTH = 345

interface Scene {
  /** Part of the address after `#`. */
  hash: string
  width: number
  height: number
  /** Height of the window for the picture that phones show. */
  phoneHeight: number
  /** Brings the window into the state of the picture. */
  prepare: (page: Page) => Promise<void>
  /** What to show. */
  part: (page: Page) => Locator
}

const workspace = (page: Page) => page.locator("#workspace")
const row = (page: Page, text: string) =>
  page.getByRole("grid").getByRole("row").filter({ hasText: text }).first()

async function openArea(page: Page, name: string): Promise<void> {
  await workspace(page).waitFor()
  await page.keyboard.press("Control+K")
  await page.getByRole("combobox").last().fill(`Open ${name}`)
  await page
    .getByRole("option", { name: `Open ${name}` })
    .first()
    .click()
}

async function filter(page: Page, query: string): Promise<void> {
  await row(page, "/v1/orders").waitFor()
  await page.keyboard.press("/")
  await page.keyboard.type(query)
  await page.keyboard.press("Enter")
}

const inspector = (page: Page) =>
  page.getByRole("region", { name: "Selected request" })

async function openOrders(page: Page): Promise<void> {
  await filter(page, "host:api.shop.test type:json")
  await row(page, "/v1/orders").click()
  await page.getByText("200 OK").first().waitFor()
}

/**
 * The windows are as narrow as the pictures are shown, because nobody can enlarge them. Only the
 * overview is wider, because it shows the whole window.
 */
const SCENES: Record<string, Scene> = {
  overview: {
    hash: "#lab?rows=2418&show=1",
    width: 1280,
    height: 800,
    phoneHeight: 700,
    prepare: openOrders,
    part: (page) => page.locator("body"),
  },
  traffic: {
    hash: "#lab?rows=2418&show=1",
    width: 730,
    height: 760,
    phoneHeight: 700,
    prepare: openOrders,
    part: workspace,
  },
  details: {
    hash: "#lab?rows=2418&show=1",
    width: 730,
    height: 1170,
    phoneHeight: 1920,
    prepare: async (page) => {
      await openOrders(page)
      await page.getByRole("tab", { name: "Details" }).click()
    },
    part: inspector,
  },
  decoder: {
    hash: "#lab?show=1",
    width: 730,
    height: 560,
    phoneHeight: 430,
    prepare: async (page) => {
      await openArea(page, "Decoder")
      await page
        .getByPlaceholder("Type or paste text")
        .fill("eyJzdWIiOiIxMDQyIiwicm9sZSI6InZpZXdlciJ9")
      // A narrow window shows one pane at a time.
      const transforms = page.getByRole("tab", { name: "Transforms" })
      if (await transforms.isVisible()) await transforms.click()
      await page.getByText("base64 decode").first().waitFor()
      await page
        .getByRole("button", { name: /base64 decode/ })
        .first()
        .click()
      await page.getByText("1 transform", { exact: true }).waitFor()
    },
    part: workspace,
  },
  agent: {
    hash: "#lab?chat=run&show=1",
    width: 730,
    height: 822,
    phoneHeight: 914,
    prepare: async (page) => {
      await openArea(page, "Agent")
      await page.getByText("Buyer B can read an order").waitFor()
    },
    part: workspace,
  },
  welcome: {
    hash: "",
    width: 690,
    height: 520,
    phoneHeight: 700,
    prepare: (page) => page.getByText("Welcome to Rawbyte").waitFor(),
    part: (page) => page.locator("body"),
  },
}

/** Turns a picture into WebP inside the browser, which saves an image library. */
async function toWebp(
  page: Page,
  png: Buffer,
  scale: number,
  quality: number
): Promise<{ bytes: Buffer; width: number; height: number }> {
  const result = await page.evaluate(
    async ([data, factor, quality]) => {
      const source = await createImageBitmap(
        await (await fetch(`data:image/png;base64,${data}`)).blob()
      )
      const width = Math.round(source.width * factor)
      const height = Math.round(source.height * factor)
      const canvas = new OffscreenCanvas(width, height)
      const context = canvas.getContext("2d")
      if (context === null) throw new Error("no canvas")
      context.imageSmoothingQuality = "high"
      context.drawImage(source, 0, 0, width, height)
      const blob = await canvas.convertToBlob({ type: "image/webp", quality })
      const bytes = new Uint8Array(await blob.arrayBuffer())
      return { bytes: Array.from(bytes), width, height }
    },
    [png.toString("base64"), scale, quality] as const
  )
  return { ...result, bytes: Buffer.from(result.bytes) }
}

const wanted = process.argv.slice(2)
const unknown = wanted.filter((name) => !(name in SCENES))
if (unknown.length > 0) throw new Error(`no such picture: ${unknown.join()}`)

mkdirSync(OUTPUT, { recursive: true })
const sizes = JSON.parse(readFileSync(SIZES, "utf8")) as PictureSizes
const app: InlineConfig = {
  root: DESKTOP,
  configFile: join(DESKTOP, "vite.config.ts"),
  // The lab is only in this kind of build.
  mode: "browser",
  build: { outDir: BUILT, emptyOutDir: true },
  preview: { port: PORT },
  logLevel: "error",
}
await build(app)
const server = await preview(app)
const browser = await chromium.launch({
  channel: process.env.RAWBYTE_BROWSER ?? "chrome",
})
try {
  // The policy of the app would refuse the conversion in its own page.
  const converter = await browser.newPage()
  for (const [name, scene] of Object.entries(SCENES)) {
    if (wanted.length > 0 && !wanted.includes(name)) continue
    const take = async (theme: string, width: number, height: number) => {
      const page = await browser.newPage({
        viewport: { width, height },
        deviceScaleFactor: SCALE,
        reducedMotion: "reduce",
        timezoneId: "UTC",
        locale: "en-US",
      })
      await page.addInitScript(
        (value) => {
          Object.defineProperty(globalThis, "__RAWBYTE_APPEARANCE__", { value })
        },
        { theme }
      )
      await page.goto(`http://127.0.0.1:${PORT}/${scene.hash}`)
      await scene.prepare(page)
      await page.mouse.move(0, 0)
      await page.evaluate(() => document.fonts.ready)
      await page.waitForTimeout(600)
      const png = await scene.part(page).screenshot({ caret: "hide" })
      if (await scene.part(page).getByText("not connected").count()) {
        throw new Error(`${name} shows an engine that is not connected`)
      }
      await page.close()
      return png
    }
    const save = async (
      file: string,
      png: Buffer,
      scale: number,
      quality: number
    ) => {
      const { bytes, width, height } = await toWebp(
        converter,
        png,
        scale,
        quality
      )
      if (bytes.length > MOST_BYTES) {
        throw new Error(`${file} has ${bytes.length} bytes`)
      }
      writeFileSync(join(OUTPUT, file), bytes)
      process.stdout.write(`${file} ${Math.round(bytes.length / 1000)} kB\n`)
      return { width, height }
    }
    for (const theme of ["dark", "light"]) {
      const wide = await take(theme, scene.width, scene.height)
      await save(`${name}-${theme}@2x.webp`, wide, 1, 0.84)
      const size = await save(`${name}-${theme}.webp`, wide, 1 / SCALE, 0.9)
      const small = await take(theme, PHONE_WIDTH, scene.phoneHeight)
      // Phones have dense screens, so one file is enough.
      const phone = await save(`${name}-${theme}-phone@2x.webp`, small, 1, 0.84)
      sizes[name] = {
        ...size,
        phone: { width: phone.width / SCALE, height: phone.height / SCALE },
      }
    }
  }
  writeFileSync(SIZES, `${JSON.stringify(sizes, null, 2)}\n`)
} finally {
  await browser.close()
  await server.close()
}
