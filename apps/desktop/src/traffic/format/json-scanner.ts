/** The kinds of JSON tokens. `broken` is anything that JSON does not allow. */
export type JsonToken =
  | "open"
  | "close"
  | "comma"
  | "colon"
  | "string"
  | "number"
  | "literal"
  | "broken"
  | "end"

const LITERALS = ["true", "false", "null"].map((word) =>
  Array.from(word, (letter) => letter.charCodeAt(0))
)

const isSpace = (byte: number) =>
  byte === 0x20 || byte === 0x0a || byte === 0x0d || byte === 0x09
const isNumber = (byte: number) =>
  (byte >= 0x30 && byte <= 0x39) ||
  byte === 0x2b ||
  byte === 0x2d ||
  byte === 0x2e ||
  byte === 0x45 ||
  byte === 0x65

/**
 * Reads JSON tokens as places in the bytes.
 *
 * Nothing is converted, so large numbers, repeated keys and broken text keep every byte. The time
 * grows only with the size of the input.
 */
export class JsonScanner {
  readonly #bytes: Uint8Array
  /** First byte of the current token. */
  start = 0
  /** The byte after the current token. */
  end = 0

  constructor(bytes: Uint8Array) {
    this.#bytes = bytes
  }

  /** Moves to the next token. */
  next(): JsonToken {
    const bytes = this.#bytes
    let at = this.end
    while (at < bytes.length && isSpace(bytes[at] ?? 0)) at += 1
    this.start = at
    if (at >= bytes.length) {
      this.end = at
      return "end"
    }
    const byte = bytes[at] ?? 0
    this.end = at + 1
    switch (byte) {
      case 0x7b:
      case 0x5b:
        return "open"
      case 0x7d:
      case 0x5d:
        return "close"
      case 0x2c:
        return "comma"
      case 0x3a:
        return "colon"
      case 0x22:
        return this.#string()
    }
    if (byte === 0x2d || (byte >= 0x30 && byte <= 0x39)) {
      while (this.end < bytes.length && isNumber(bytes[this.end] ?? 0)) {
        this.end += 1
      }
      return "number"
    }
    const word = LITERALS.find((letters) =>
      letters.every((letter, index) => bytes[at + index] === letter)
    )
    if (!word) return "broken"
    this.end = at + word.length
    return "literal"
  }

  #string(): JsonToken {
    const bytes = this.#bytes
    let at = this.end
    while (at < bytes.length && bytes[at] !== 0x22) {
      at += bytes[at] === 0x5c ? 2 : 1
    }
    if (at >= bytes.length) {
      this.end = bytes.length
      return "broken"
    }
    this.end = at + 1
    return "string"
  }
}
