import type { SearchEntry } from "../content/pages.ts"

/** One result, with the part of the text that matched. */
export interface SearchResult {
  entry: SearchEntry
  excerpt: string
}

const MAX_RESULTS = 20
const BEFORE_MATCH = 24
const EXCERPT = 160

/** Splits what was typed into lower-case words. */
export const wordsOf = (query: string): string[] =>
  query.toLowerCase().split(/\s+/).filter(Boolean)

/**
 * Finds entries that contain every word, best first.
 *
 * A title counts more than a heading, a heading more than text, and the start of a word more than
 * its middle.
 */
export function search(
  entries: readonly SearchEntry[],
  query: string
): SearchResult[] {
  const words = wordsOf(query)
  if (words.length === 0) return []
  return entries
    .map((entry) => ({ entry, score: score(entry, words) }))
    .filter(({ score }) => score > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, MAX_RESULTS)
    .map(({ entry }) => ({ entry, excerpt: excerpt(entry.text, words) }))
}

function score(entry: SearchEntry, words: readonly string[]): number {
  let total = 0
  for (const word of words) {
    const best = Math.max(
      // Only the entry of the page itself, or every section of it would come first.
      entry.heading === "" ? rate(entry.page, word) * 10 : 0,
      rate(entry.heading, word) * 6,
      rate(entry.text, word)
    )
    if (best === 0 && rate(entry.page, word) === 0) return 0
    total += best
  }
  return total
}

function rate(text: string, word: string): number {
  const lower = text.toLowerCase()
  const at = lower.indexOf(word)
  if (at === -1) return 0
  if (lower === word) return 3
  return startsWord(lower, word) ? 2 : 1
}

function startsWord(text: string, word: string): boolean {
  for (
    let at = text.indexOf(word);
    at !== -1;
    at = text.indexOf(word, at + 1)
  ) {
    if (at === 0 || !/[\p{L}\p{N}]/u.test(text[at - 1] ?? "")) return true
  }
  return false
}

function excerpt(text: string, words: readonly string[]): string {
  const lower = text.toLowerCase()
  const found = words.map((word) => lower.indexOf(word)).filter((at) => at >= 0)
  const at = found.length === 0 ? 0 : Math.min(...found)
  if (at <= BEFORE_MATCH) return text.slice(0, EXCERPT)
  const start = text.indexOf(" ", at - BEFORE_MATCH) + 1
  return `... ${text.slice(Math.min(start, at), at + EXCERPT)}`
}

/** Splits a text into parts that match a word and parts that do not. */
export function markWords(
  text: string,
  words: readonly string[]
): { text: string; isMatch: boolean }[] {
  if (words.length === 0) return [{ text, isMatch: false }]
  const pattern = words
    .toSorted((a, b) => b.length - a.length)
    .map((word) => word.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&"))
    .join("|")
  return text
    .split(new RegExp(`(${pattern})`, "iu"))
    .map((part, index) => ({ text: part, isMatch: index % 2 === 1 }))
    .filter((part) => part.text !== "")
}
