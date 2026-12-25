/** Bytes that were read, or the place of the first character that does not fit. */
export type HexReading =
  { bytes: Uint8Array } | { problem: "character" | "half"; at: number }

const digitOf = (code: number) => {
  if (code >= 0x30 && code <= 0x39) return code - 0x30
  const lower = code | 0x20
  return lower >= 0x61 && lower <= 0x66 ? lower - 0x57 : -1
}

/**
 * Reads pairs of hexadecimal digits. Spaces and line ends may stand between pairs.
 *
 * Anything else is refused and never skipped, because skipping would change the bytes in silence.
 */
export function readHex(text: string): HexReading {
  const bytes = new Uint8Array(text.length >> 1)
  let count = 0
  let at = 0
  while (at < text.length) {
    const code = text.charCodeAt(at)
    if (code === 0x20 || (code >= 0x09 && code <= 0x0d)) {
      at += 1
      continue
    }
    const high = digitOf(code)
    if (high < 0) return { problem: "character", at }
    const low = at + 1 < text.length ? digitOf(text.charCodeAt(at + 1)) : -1
    if (low < 0) return { problem: "half", at }
    bytes[count] = high * 16 + low
    count += 1
    at += 2
  }
  return { bytes: bytes.slice(0, count) }
}
