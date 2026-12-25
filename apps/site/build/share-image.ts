/**
 * Draws the pictures that have to be PNG files: the one that other sites show next to a link, and
 * the icon for phones. Run it with `pnpm share-image` after a change of the design.
 */

import { readFileSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { chromium } from "@playwright/test"
import { createServer } from "vite"

import { BASE_PATH } from "../site.config.ts"

const PUBLIC = join(import.meta.dirname, "../public")
const ICON_SIZE = 180

const server = await createServer()
await server.listen()
const browser = await chromium.launch({
  channel: process.env.RAWBYTE_BROWSER ?? "chrome",
})
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 } })
  const { port } = server.config.server
  await page.goto(`http://127.0.0.1:${port}${BASE_PATH}share-image/`)
  await page.evaluate(() => document.fonts.ready)
  await page.screenshot({ path: join(PUBLIC, "share.png") })

  await page.setViewportSize({ width: ICON_SIZE, height: ICON_SIZE })
  const icon = readFileSync(join(PUBLIC, "icon.svg")).toString("base64")
  await page.goto(`data:image/svg+xml;base64,${icon}`)
  writeFileSync(join(PUBLIC, "touch-icon.png"), await page.screenshot())
} finally {
  await browser.close()
  await server.close()
}
