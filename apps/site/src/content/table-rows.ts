import type { Tokens } from "marked"

import { flatten, isPart } from "../markdown/parts.ts"
import { collapse, plainText } from "../markdown/plain-text.ts"
import type { DocPage } from "./pages.ts"

/**
 * Reads rows from the tables of a page, so that a short extract elsewhere cannot differ from it.
 *
 * @param path Address of the page.
 * @param names First cells of the wanted rows, in the wanted order.
 * @returns The cells of each row as text.
 * @throws {Error} When the page or a row does not exist.
 */
export function rowsOf(
  pages: readonly DocPage[],
  path: string,
  names: readonly string[]
): string[][] {
  const page = pages.find((entry) => entry.path === path)
  if (page === undefined) throw new Error(`there is no page ${path}`)
  const rows = flatten(page.tokens)
    .filter((token): token is Tokens.Table => token.type === "table")
    .flatMap((table) => table.rows)
    .map((row) => row.map((cell) => collapse(plainText(cell.tokens))))
  return names.map((name) => {
    const row = rows.find((cells) => cells[0] === name)
    if (row === undefined) throw new Error(`${path} has no row ${name}`)
    return row
  })
}

/** Counts the numbered steps of a page. */
export function stepsOf(pages: readonly DocPage[], path: string): number {
  const page = pages.find((entry) => entry.path === path)
  if (page === undefined) throw new Error(`there is no page ${path}`)
  const steps = page.tokens.filter(isPart).find(({ name }) => name === "steps")
  const count = steps?.tokens.filter(({ type }) => type === "heading").length
  if (count === undefined) throw new Error(`${path} has no steps`)
  return count
}
