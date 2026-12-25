import type { ReactElement } from "react"
import { renderToStaticMarkup } from "react-dom/server"

import { SITE_URL } from "../site.config.ts"
import { loadLegalPages, loadPages, searchEntries } from "./content/pages.ts"
import { plainMarkdown } from "./content/plain-markdown.ts"
import { renderDocument, type PageInfo, type SiteAssets } from "./document.ts"
import { createHighlight } from "./markdown/highlight.ts"
import { DocsPage } from "./pages/docs.tsx"
import { DocsIndex } from "./pages/docs-index.tsx"
import { Landing } from "./pages/landing.tsx"
import { LegalPage } from "./pages/legal.tsx"
import { NotFound } from "./pages/not-found.tsx"
import { ShareImage } from "./pages/share-image.tsx"

export type { SiteAssets }

/** One file of the finished site. */
export interface OutputFile {
  /** Path below the output folder. */
  path: string
  contents: string
}

/**
 * Renders the whole site.
 *
 * @param assets The built files, or `null` during development.
 */
export async function renderSite(
  assets: SiteAssets | null
): Promise<OutputFile[]> {
  const highlight = await createHighlight()
  const pages = loadPages()
  const legal = loadLegalPages()

  const page = (file: string, info: PageInfo, element: ReactElement) => {
    try {
      const body = renderToStaticMarkup(element)
      return { path: file, contents: renderDocument(info, body, assets) }
    } catch (error) {
      throw new Error(`${file}: ${(error as Error).message}`, { cause: error })
    }
  }
  const files = [
    page(
      "index.html",
      {
        path: "/",
        title: "Rawbyte: a workbench for authorized security testing",
        description:
          "A free, open-source desktop workbench where you and an AI agent test the same traffic inside one enforced scope, and every finding is reproduced.",
      },
      <Landing />
    ),
    page(
      "docs/index.html",
      {
        path: "/docs/",
        title: "Documentation - Rawbyte",
        description:
          "Install guides, a first authorized test, every area of the workbench, all pack checks and the complete reference of Rawbyte.",
      },
      <DocsIndex pages={pages} />
    ),
    ...pages.map((entry) =>
      page(
        `${entry.path.slice(1)}index.html`,
        {
          path: entry.path,
          title: `${entry.title} - Rawbyte`,
          description: entry.description,
        },
        <DocsPage page={entry} pages={pages} highlight={highlight} />
      )
    ),
    ...legal.map((entry) =>
      page(
        `${entry.path.slice(1)}index.html`,
        {
          path: entry.path,
          title: `${entry.title} - Rawbyte`,
          description: entry.description,
        },
        <LegalPage page={entry} highlight={highlight} />
      )
    ),
    page(
      "404.html",
      {
        path: "/404.html",
        title: "Page not found - Rawbyte",
        description: "There is no page at this address.",
        isListed: false,
      },
      <NotFound />
    ),
  ]
  if (assets === null) {
    files.push(
      page(
        "share-image/index.html",
        { path: "/share-image/", title: "Share image", description: "" },
        <ShareImage />
      )
    )
  }

  const listed = [
    "/",
    "/docs/",
    ...[...pages, ...legal].map(({ path }) => path),
  ]
  return [
    ...files,
    ...pages.map((entry) => ({
      path: `${entry.path.slice(1, -1)}.md`,
      contents: plainMarkdown(entry),
    })),
    {
      path: "search.json",
      contents: JSON.stringify([
        ...pages.flatMap((entry) => searchEntries(entry, entry.section)),
        ...legal.flatMap((entry) => searchEntries(entry, "Legal")),
      ]),
    },
    { path: "sitemap.xml", contents: sitemap(listed) },
    {
      path: "robots.txt",
      contents: `User-agent: *\nAllow: /\n\nSitemap: ${SITE_URL}sitemap.xml\n`,
    },
  ]
}

function sitemap(paths: readonly string[]): string {
  const urls = paths.map(
    (path) => `  <url><loc>${new URL(path.slice(1), SITE_URL).href}</loc></url>`
  )
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join("\n")}\n</urlset>\n`
}
