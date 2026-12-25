import { createHash } from "node:crypto"

import globals from "../../../packages/ui/src/styles/globals.css?raw"
import { extractTokens, tokenValue } from "../build/tokens.ts"
import { SITE_URL } from "../site.config.ts"
import { href } from "./href.ts"
import firstPaint from "./scripts/first-paint.js?raw"
import sidebarState from "./scripts/sidebar-state.js?raw"

/** Addresses of the built files, with the base path. */
export interface SiteAssets {
  styles: string
  script: string
  font: string
}

/** What one page says about itself. */
export interface PageInfo {
  /** Address below the base path, such as `/docs/`. */
  path: string
  title: string
  description: string
  /** False for pages that no search engine should list. */
  isListed?: boolean
}

const { light, dark } = extractTokens(globals)
const COLORS = {
  light: tokenValue(light, "background"),
  dark: tokenValue(dark, "background"),
}

const SHARE_IMAGE = new URL("share.png", SITE_URL).href
const SHARE_TEXT =
  "Rawbyte: a workbench for authorized security testing where every connection passes one gate."

const escape = (text: string) =>
  text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")

/**
 * GitHub Pages cannot send headers, so the policy is in the page. `frame-ancestors` and reporting
 * do not work there.
 */
function contentPolicy(): string {
  const hashes = [firstPaint, sidebarState].map(
    (script) =>
      `'sha256-${createHash("sha256").update(script).digest("base64")}'`
  )
  return [
    "default-src 'none'",
    `script-src 'self' ${hashes.join(" ")}`,
    "style-src 'self'",
    "img-src 'self'",
    "font-src 'self'",
    "connect-src 'self'",
    "base-uri 'none'",
    "form-action 'none'",
    "require-trusted-types-for 'script'",
    "trusted-types 'none'",
  ].join("; ")
}

/** Fills the place that the sidebar keeps for its script. */
const withSidebarScript = (body: string) =>
  body.replace(
    '<script data-inline="sidebar"></script>',
    () => `<script>${sidebarState}</script>`
  )

/**
 * Puts the head around a page.
 *
 * @param info What the page says about itself.
 * @param body The rendered page.
 * @param assets The built files, or `null` during development, when Vite serves the sources and
 *   needs inline scripts and styles of its own.
 */
export function renderDocument(
  info: PageInfo,
  body: string,
  assets: SiteAssets | null
): string {
  const title = escape(info.title)
  const description = escape(info.description)
  const address = escape(new URL(info.path.slice(1), SITE_URL).href)
  const { styles, script } = assets ?? {
    styles: href("/src/styles/site.css"),
    script: href("/src/scripts/site.ts"),
  }
  const head = [
    '<meta charset="utf-8">',
    assets &&
      `<meta http-equiv="Content-Security-Policy" content="${escape(contentPolicy())}">`,
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
    '<meta name="referrer" content="no-referrer">',
    `<title>${title}</title>`,
    `<meta name="description" content="${description}">`,
    info.isListed === false
      ? '<meta name="robots" content="noindex">'
      : `<link rel="canonical" href="${address}">`,
    '<meta name="color-scheme" content="dark light">',
    `<meta name="theme-color" content="${COLORS.dark}" data-dark="${COLORS.dark}" data-light="${COLORS.light}">`,
    `<script>${firstPaint}</script>`,
    assets &&
      `<link rel="preload" href="${assets.font}" as="font" type="font/woff2" crossorigin>`,
    `<link rel="stylesheet" href="${styles}">`,
    `<link rel="icon" href="${href("/icon.svg")}" type="image/svg+xml">`,
    `<link rel="apple-touch-icon" href="${href("/touch-icon.png")}">`,
    '<meta property="og:type" content="website">',
    '<meta property="og:site_name" content="Rawbyte">',
    `<meta property="og:title" content="${title}">`,
    `<meta property="og:description" content="${description}">`,
    `<meta property="og:url" content="${address}">`,
    `<meta property="og:image" content="${SHARE_IMAGE}">`,
    '<meta property="og:image:width" content="1200">',
    '<meta property="og:image:height" content="630">',
    `<meta property="og:image:alt" content="${escape(SHARE_TEXT)}">`,
    '<meta name="twitter:card" content="summary_large_image">',
    `<script type="module" src="${script}"></script>`,
  ].filter((line) => typeof line === "string")
  return `<!doctype html>\n<html lang="en" class="dark">\n<head>\n${head.join("\n")}\n</head>\n<body>${withSidebarScript(body)}</body>\n</html>\n`
}
