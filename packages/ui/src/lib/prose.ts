/**
 * Prepares sentences by a model for display.
 *
 * It is as strict as `untrusted-text.ts` about characters that hide or move others, but leaves alone
 * what ordinary writing needs: joined emoji, narrow spaces, and the joiners of Arabic and Indic
 * scripts.
 */
import {
  isHidden,
  piecesOf,
  type TextPiece,
} from "@rawbyte/ui/lib/untrusted-text"

const PICTURE =
  "\\p{Extended_Pictographic}(?:\\p{Emoji_Modifier}|\\ufe0f)?(?:\\u200d\\p{Extended_Pictographic}(?:\\p{Emoji_Modifier}|\\ufe0f)?)*"
const JOINING =
  "\\p{Script=Arabic}\\p{Script=Devanagari}\\p{Script=Bengali}\\p{Script=Tamil}\\p{Script=Malayalam}\\p{Script=Sinhala}"
const ORDINARY = new RegExp(
  `${PICTURE}|[0-9#*]\\ufe0f\\u20e3|(?<=[${JOINING}])[\\u200c\\u200d](?=[${JOINING}])`,
  "gu"
)
const SPACES = /[\t\n\r\u00a0\u2002-\u200a\u202f\u205f\u3000]/g

/**
 * Splits a sentence into visible pieces and labels for characters that would deceive.
 *
 * @param text One paragraph or line. Line breaks in it become spaces.
 */
export function prosePieces(text: string): TextPiece[] {
  const line = text.replace(SPACES, " ")
  const pieces: TextPiece[] = []
  const add = (part: string) => {
    if (part !== "") pieces.push(...piecesOf(part, part.length).pieces)
  }
  let end = 0
  for (const { 0: ordinary, index } of line.matchAll(ORDINARY)) {
    add(line.slice(end, index))
    pieces.push({ text: ordinary, isMark: false })
    end = index + ordinary.length
  }
  add(line.slice(end))
  return pieces
}

/** Counts characters in code that cannot be seen, apart from line breaks and tabs. */
export function countHidden(code: string): number {
  let count = 0
  // PERF: Almost all code is plain ASCII, which one native search can tell.
  if (!/[^\t\n\x20-\x7e]/.test(code)) return 0
  for (const character of code) {
    if (character !== "\n" && character !== "\t" && isHidden(character)) {
      count += 1
    }
  }
  return count
}

/**
 * Prepares code for the clipboard: without hidden characters, and without the last line break, which
 * would make a terminal run the command at once.
 */
export function copyableCode(code: string): string {
  let clean = code
  if (countHidden(code) > 0) {
    clean = ""
    for (const character of code) {
      if (character === "\n" || character === "\t" || !isHidden(character)) {
        clean += character
      }
    }
  }
  return clean.replace(/\n+$/, "")
}
