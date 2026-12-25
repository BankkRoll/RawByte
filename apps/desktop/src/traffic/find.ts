import type { FindResult } from "./source.ts"

const lowerOf = (byte: number) =>
  byte >= 0x41 && byte <= 0x5a ? byte + 0x20 : byte

/** Compared bytes between two chances to stop. */
const STEP = 65_536

/**
 * Finds plain text in bytes that are already in memory.
 *
 * Only the case of ASCII letters is ignored. Regular expressions are never run here, because one
 * can hold the window for hours.
 */
export function* findText(
  bytes: Uint8Array,
  pattern: Uint8Array,
  matchCase: boolean,
  limit: number
): Generator<undefined, FindResult> {
  const fold = matchCase ? (byte: number) => byte : lowerOf
  const wanted = pattern.map(fold)
  const matches: FindResult["matches"] = []
  const last = bytes.length - wanted.length
  if (wanted.length === 0) return { matches, more: false }
  let at = 0
  let work = 0
  while (at <= last) {
    if (work >= STEP) {
      work = 0
      yield
    }
    let index = 0
    while (
      index < wanted.length &&
      fold(bytes[at + index] ?? 0) === wanted[index]
    ) {
      index += 1
    }
    work += index + 1
    if (index < wanted.length) {
      at += 1
      continue
    }
    if (matches.length >= limit) return { matches, more: true }
    matches.push({ offset: at, length: wanted.length })
    at += wanted.length
  }
  return { matches, more: false }
}
