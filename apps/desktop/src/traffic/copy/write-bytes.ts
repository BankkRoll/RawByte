import { exactTextOf } from "../format/bytes.ts"

/** The forms in which bytes can be copied. */
export type CopyForm = "text" | "base64" | "hex"

const DIGITS = Uint8Array.from("0123456789abcdef", (digit) =>
  digit.charCodeAt(0)
)
const SPACE = 0x20

/** Writes bytes as pairs of digits with a space between them. */
function hexOf(bytes: Uint8Array): string {
  // One string for each byte would stop the window for seconds with a large message.
  const written = new Uint8Array(Math.max(0, bytes.length * 3 - 1)).fill(SPACE)
  for (let index = 0; index < bytes.length; index += 1) {
    const byte = bytes[index] ?? 0
    written[index * 3] = DIGITS[byte >> 4] ?? 0
    written[index * 3 + 1] = DIGITS[byte & 0xf] ?? 0
  }
  return new TextDecoder().decode(written)
}

/** Writes bytes in a form, or returns null when that form would change them. */
export function writeBytes(bytes: Uint8Array, form: "base64" | "hex"): string
export function writeBytes(bytes: Uint8Array, form: CopyForm): string | null
export function writeBytes(bytes: Uint8Array, form: CopyForm): string | null {
  // Windows ends clipboard text at the first zero byte, so the rest would be lost.
  if (form === "text") return bytes.includes(0) ? null : exactTextOf(bytes)
  if (form === "hex") return hexOf(bytes)
  let binary = ""
  for (let at = 0; at < bytes.length; at += 32_768) {
    binary += String.fromCharCode(...bytes.subarray(at, at + 32_768))
  }
  return btoa(binary)
}
