/**
 * Turns text from a target into text that cannot deceive the reader.
 *
 * Characters that are invisible, that move other characters or that control a terminal are replaced
 * by a readable label. The label is drawn differently from the text around it, so a target cannot
 * fake one.
 */

/** A piece of text, or the label of a character that would not be visible. */
export type TextPiece = { text: string; isMark: boolean }

// Everything without a visible shape: controls, format characters, unassigned and private ones, every
// space except the normal one, fillers, and U+FFFD, which stands for bytes that are not text.
const HIDDEN =
  "(?! )[\\p{C}\\p{Z}\\p{Default_Ignorable_Code_Point}\\u2800\\ufffd]"
const HIDDEN_CHARACTER = new RegExp(HIDDEN, "u")
const HIDDEN_CHARACTERS = new RegExp(HIDDEN, "gu")

// Letters of other scripts, and full-width forms, that look like ASCII ones.
const LOOK_ALIKE =
  /[\u0405\u0406\u0408\u0410\u0412\u0415\u041a\u041c-\u041e\u0420-\u0422\u0425\u0430\u0435\u043e\u0440\u0441\u0443\u0445\u0455\u0456\u0458\u04bb\u0501\u051b\u051d\u0391\u0392\u0395-\u0397\u0399\u039a\u039c\u039d\u039f\u03a1\u03a4\u03a5\u03a7\u03b1\u03bd\u03bf\u03c1\uff01-\uff5e]/u

const SHORT_NAMES: ReadonlyMap<string, string> = new Map([
  ["\t", "\\t"],
  ["\n", "\\n"],
  ["\r", "\\r"],
])

/** Whether a character has no visible shape of its own, or changes how others are shown. */
export function isHidden(character: string): boolean {
  return HIDDEN_CHARACTER.test(character)
}

/** Whether a character looks like an ASCII one without being it. */
export function isLookAlike(character: string): boolean {
  return LOOK_ALIKE.test(character)
}

/** Writes a character as a label, such as `\x1B` or `\u{202E}`. */
export function labelOf(character: string): string {
  const short = SHORT_NAMES.get(character)
  if (short !== undefined) return short
  const code = character.codePointAt(0) ?? 0
  const digits = code.toString(16).toUpperCase()
  return code < 0x100 ? `\\x${digits.padStart(2, "0")}` : `\\u{${digits}}`
}

/**
 * Splits text into visible pieces and labels.
 *
 * @param text Text from a target.
 * @param limit Longest part to read, in UTF-16 units. The cost depends on it and not on the text.
 * @returns The pieces, and whether something was left out.
 */
export function piecesOf(
  text: string,
  limit: number
): { pieces: TextPiece[]; isCut: boolean } {
  const isCut = text.length > limit
  const part = isCut ? text.slice(0, limit) : text
  const pieces: TextPiece[] = []
  let end = 0
  for (const { 0: character, index } of part.matchAll(HIDDEN_CHARACTERS)) {
    if (index > end)
      pieces.push({ text: part.slice(end, index), isMark: false })
    pieces.push({ text: labelOf(character), isMark: true })
    end = index + character.length
  }
  if (end < part.length) pieces.push({ text: part.slice(end), isMark: false })
  return { pieces, isCut }
}

/**
 * Writes text from a target as one safe line, for places that take only a string, such as a tooltip
 * or an accessible name.
 */
export function inert(text: string, limit = 500): string {
  const { pieces, isCut } = piecesOf(text, limit)
  return pieces.map((piece) => piece.text).join("") + (isCut ? "\u2026" : "")
}

/** A host name, written so that it cannot pass for another one. */
export type ShownHost = {
  text: string
  /** Whether it has letters outside ASCII, which can look like another name. */
  isInternational: boolean
}

/**
 * Writes a host name in the ASCII form that is used on the wire.
 *
 * @example shownHost("\u0430pple.test").text // "xn--pple-43d.test"
 */
export function shownHost(host: string): ShownHost {
  const isInternational = /(?:^|\.)xn--/i.test(host)
  if (/^[\x21-\x7e]*$/.test(host)) return { text: host, isInternational }
  try {
    const { hostname } = new URL(`http://${host.slice(0, 1_000)}`)
    // An address with a path or a user in it is not a host name, so it stays as it was sent.
    if (hostname !== "" && !/[/?#@\\\s]/.test(host)) {
      return { text: hostname, isInternational: true }
    }
  } catch {
    // Not a valid name. The caller shows it with labels for everything unusual.
  }
  const text = Array.from(host.slice(0, 1_000), (character) =>
    /[\x20-\x7e]/.test(character) ? character : labelOf(character)
  ).join("")
  return { text, isInternational: true }
}
