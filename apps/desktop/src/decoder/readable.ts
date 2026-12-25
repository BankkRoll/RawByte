/** What the bytes of a value look like, for choosing how to show them. */
import { isHidden } from "@rawbyte/ui/lib/untrusted-text"

import { structureKind } from "@/comparison/structure"
import { exactTextOf } from "@/traffic/format/bytes"

/** Longest character in UTF-8. */
const LONGEST = 4

/**
 * Whether bytes are valid text.
 *
 * @param isCut Whether more bytes follow, so that the last character may be incomplete.
 */
export function isText(bytes: Uint8Array, isCut: boolean): boolean {
  if (exactTextOf(bytes) !== null) return true
  if (!isCut) return false
  for (let left = 1; left < LONGEST; left += 1) {
    if (exactTextOf(bytes.subarray(0, bytes.length - left)) !== null) {
      return true
    }
  }
  return false
}

/** Counts characters that cannot be seen or that move others. Line ends and tabs do not count. */
export function countHidden(text: string): number {
  let count = 0
  for (const character of text) {
    if (!"\t\r\n".includes(character) && isHidden(character)) count += 1
  }
  return count
}

/** The format whose tree can be shown, or null. */
export function treeKind(bytes: Uint8Array): "json" | "form" | "xml" | null {
  const kind = structureKind(bytes)
  if (kind !== null) return kind
  const first = bytes.find((byte) => byte > 0x20)
  return first === 0x3c ? "xml" : null
}
