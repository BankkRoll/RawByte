/** Name below the output folder, and the text of each text file. */
export type SiteFiles = ReadonlyMap<string, string>

/** Elements that make a browser load something. A link that a person clicks is not one. */
const LOADING_TAG =
  /<(?:script|img|source|iframe|video|audio|embed|object|input|track|use|image|link)\b[^>]*>/g
const ADDRESS = /\s(src|srcset|href|data|poster)="([^"]*)"/g
const ANCHOR = /<a\b[^>]*?\shref="([^"]*)"/g
const REMOTE = /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i
/** Addresses in the head that only name something. */
const NAMING_LINK = /\brel="canonical"/

/**
 * Checks every page, script and stylesheet of the finished site.
 *
 * @param files The whole output.
 * @param siteUrl Where the site is served.
 * @returns One line for each problem.
 */
export function findProblems(files: SiteFiles, siteUrl: string): string[] {
  const base = new URL(siteUrl).pathname
  const problems: string[] = []
  for (const [name, text] of files) {
    if (name.endsWith(".html")) {
      problems.push(...checkPage(name, text, files, base))
    }
    if (name.endsWith(".css")) problems.push(...checkStyles(name, text))
    if (name.endsWith(".js")) problems.push(...checkScript(name, text))
    if (name === "sitemap.xml") {
      problems.push(...checkSitemap(text, files, siteUrl))
    }
  }
  return problems
}

function checkPage(
  name: string,
  html: string,
  files: SiteFiles,
  base: string
): string[] {
  const problems: string[] = []
  const report = (problem: string) => problems.push(`${name}: ${problem}`)

  const loaded = [...html.matchAll(LOADING_TAG)]
    .map((match) => match[0])
    .filter((tag) => !NAMING_LINK.test(tag))
    .flatMap(addressesOf)
  for (const address of loaded) {
    if (REMOTE.test(address)) report(`loads ${address}`)
    else if (!exists(address, files, base)) report(`${address} does not exist`)
  }
  if (/\sstyle="|<style\b/.test(html)) report("has an inline style")
  if (/\son[a-z]+="/.test(html)) report("has an inline event handler")
  if (!html.includes('http-equiv="Content-Security-Policy"')) {
    report("has no content policy")
  }

  const ids = [...html.matchAll(/\sid="([^"]*)"/g)].map((match) => match[1])
  if (new Set(ids).size !== ids.length) report("uses an id twice")

  for (const match of html.matchAll(ANCHOR)) {
    const address = match[1] ?? ""
    if (address.startsWith("https://")) continue
    if (REMOTE.test(address)) report(`links to ${address}`)
    else if (address.startsWith("#")) {
      if (!hasAnchor(html, address.slice(1))) report(`${address} is missing`)
    } else if (!exists(address, files, base)) {
      report(`${address} does not exist`)
    }
  }
  return problems
}

/** Every address of one element. A `srcset` holds several, each with its size. */
const addressesOf = (tag: string) =>
  [...tag.matchAll(ADDRESS)].flatMap(([, name, value = ""]) =>
    name === "srcset"
      ? value.split(",").map((part) => part.trim().split(/\s/)[0] ?? "")
      : [value]
  )

/** Whether an address below the base path leads to a file, and to a place in it. */
function exists(address: string, files: SiteFiles, base: string): boolean {
  if (!address.startsWith(base)) return false
  const [path = "", anchor] = address.slice(base.length).split("#")
  const name = path === "" || path.endsWith("/") ? `${path}index.html` : path
  const text = files.get(name)
  if (text === undefined) return false
  return anchor === undefined || hasAnchor(text, anchor)
}

const hasAnchor = (html: string, anchor: string) =>
  html.includes(` id="${decodeURIComponent(anchor)}"`)

function checkStyles(name: string, css: string): string[] {
  return [...css.matchAll(/url\(\s*["']?([^"')]+)|@import\s+["']([^"']+)/g)]
    .map((match) => match[1] ?? match[2] ?? "")
    .filter((address) => REMOTE.test(address))
    .map((address) => `${name}: loads ${address}`)
}

function checkScript(name: string, script: string): string[] {
  return [
    ...script.matchAll(/["'`](?:https?:|wss?:)?\/\/[a-z0-9][^"'`]*/gi),
  ].map((match) => `${name}: names ${match[0].slice(1)}`)
}

function checkSitemap(
  xml: string,
  files: SiteFiles,
  siteUrl: string
): string[] {
  return [...xml.matchAll(/<loc>([^<]*)<\/loc>/g)]
    .map((match) => match[1] ?? "")
    .filter(
      (address) =>
        !address.startsWith(siteUrl) ||
        !files.has(`${address.slice(siteUrl.length)}index.html`)
    )
    .map((address) => `sitemap.xml: ${address} does not exist`)
}
