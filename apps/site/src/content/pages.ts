/** Every page written in Markdown: loading, order, headings and the text for search. */

import type { Token, Tokens } from "marked"

import { flatten, readMarkdown } from "../markdown/parts.ts"
import { collapse, createSlugger, plainText } from "../markdown/plain-text.ts"
import {
  GROUPS,
  SECTIONS,
  readLegalPage,
  readPage,
  type LegalHead,
  type PageHead,
} from "./schema.ts"

/** One heading that can be linked to. */
export interface Heading {
  id: string
  text: string
  level: 2 | 3
}

/** The text of one page. */
export interface Article {
  title: string
  description: string
  /** Address below the base path, such as `/docs/start/updates/`. */
  path: string
  /** File below its content folder, such as `start/updates.md`. */
  file: string
  /** The text as it is written in the file. */
  source: string
  tokens: Token[]
  /** Headings in reading order. */
  headings: Heading[]
}

/** One documentation page. */
export interface DocPage extends Article, PageHead {}

/** One legal page, such as the privacy policy. */
export interface LegalPage extends Article, LegalHead {}

/** One entry of the search index: the page, or one of its headings. */
export interface SearchEntry {
  path: string
  page: string
  section: string
  heading: string
  text: string
}

/**
 * Reads one page.
 *
 * @param file File below the content folder.
 * @param source The whole file.
 * @throws {Error} With the file name, when a rule for pages is broken.
 */
export function parsePage(file: string, source: string): DocPage {
  try {
    const { head, body } = readPage(source)
    const match = /^([a-z]+)\/([a-z0-9]+(?:-[a-z0-9]+)*)\.md$/.exec(file)
    if (match?.[1] !== head.section.toLowerCase()) {
      throw new Error("the folder must be the section in lower case")
    }
    return {
      ...head,
      path: `/docs/${file.slice(0, -".md".length)}/`,
      file,
      ...readText(body),
    }
  } catch (error) {
    throw new Error(`${file}: ${(error as Error).message}`, { cause: error })
  }
}

function readText(
  body: string
): Pick<Article, "source" | "tokens" | "headings"> {
  const tokens = readMarkdown(body)
  const slug = createSlugger()
  const headings = flatten(tokens)
    .filter((token): token is Tokens.Heading => token.type === "heading")
    .map(({ depth, tokens }): Heading => {
      if (depth !== 2 && depth !== 3) {
        throw new Error("use only ## and ### for headings")
      }
      const text = collapse(plainText(tokens))
      return { id: slug(text), text, level: depth }
    })
  return { source: body, tokens, headings }
}

/**
 * Puts pages in reading order.
 *
 * @throws {Error} When two pages of a section or group have the same place.
 */
export function sortPages(pages: readonly DocPage[]): DocPage[] {
  const place = ({ section, group }: DocPage) =>
    SECTIONS.indexOf(section) * GROUPS.length +
    (group === null ? 0 : GROUPS.indexOf(group))
  const sorted = pages.toSorted(
    (a, b) => place(a) - place(b) || a.order - b.order
  )
  sorted.forEach((page, index) => {
    const next = sorted[index + 1]
    if (
      next?.section === page.section &&
      next.group === page.group &&
      next.order === page.order
    ) {
      throw new Error(`${page.file} and ${next.file} have the same order`)
    }
  })
  return sorted
}

/** Loads every page in reading order. */
export function loadPages(): DocPage[] {
  const files = import.meta.glob<string>("./docs/**/*.md", {
    query: "?raw",
    import: "default",
    eager: true,
  })
  return sortPages(
    Object.entries(files).map(([name, source]) =>
      parsePage(name.slice("./docs/".length), source)
    )
  )
}

/** Loads the legal pages in alphabetical order. */
export function loadLegalPages(): LegalPage[] {
  const files = import.meta.glob<string>("./legal/*.md", {
    query: "?raw",
    import: "default",
    eager: true,
  })
  return Object.entries(files).map(([name, source]) => {
    const file = name.slice("./legal/".length)
    try {
      const { head, body } = readLegalPage(source)
      const path = `/${file.slice(0, -".md".length)}/`
      return { ...head, path, file, ...readText(body) }
    } catch (error) {
      throw new Error(`${file}: ${(error as Error).message}`, { cause: error })
    }
  })
}

/**
 * Splits a page at its headings, so that a search result can lead to the right place.
 *
 * @param section The group that a result shows beside the title.
 */
export function searchEntries(page: Article, section: string): SearchEntry[] {
  const base = { page: page.title, section }
  const entries: SearchEntry[] = [
    { ...base, path: page.path, heading: "", text: page.description },
  ]
  let parts: Token[] = []
  let next = 0
  const finish = () => {
    const last = entries.at(-1)
    if (last) last.text = collapse(`${last.text} ${plainText(parts)}`)
    parts = []
  }
  for (const token of flatten(page.tokens)) {
    const heading = token.type === "heading" ? page.headings[next] : undefined
    if (heading === undefined) {
      parts.push(token)
      continue
    }
    finish()
    next += 1
    entries.push({
      ...base,
      path: `${page.path}#${heading.id}`,
      heading: heading.text,
      text: "",
    })
  }
  finish()
  return entries
}
