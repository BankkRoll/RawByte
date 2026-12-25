import type { Charset } from "@rawbyte/ui/lib/message-lines"
import { CHARSETS, utf8Length } from "@rawbyte/ui/lib/message-lines"

/** What is known about the character set of a body. */
export type CharsetFacts = {
  /** The name in `Content-Type`, exactly as sent, or null. */
  declared: string | null
  /** What the bytes look like: a byte order mark, or valid UTF-8 beyond ASCII. */
  detected: Charset | null
  /** What to use unless the person chooses another one. */
  suggested: Charset
}

const CHECKED_BYTES = 65_536

/** Finds a supported character set by any of its usual names. */
export function charsetNamed(name: string): Charset | null {
  try {
    const { encoding } = new TextDecoder(name.trim())
    return CHARSETS.find((charset) => charset === encoding) ?? null
  } catch {
    return null
  }
}

/** Reads the `charset` parameter of a content type. */
export function declaredCharset(contentType: string | null): string | null {
  const match = /;\s*charset\s*=\s*(?:"([^"]*)"|([^\s;"]+))/i.exec(
    (contentType ?? "").slice(0, 1_000)
  )
  return match?.[1] ?? match?.[2] ?? null
}

function detect(bytes: Uint8Array): Charset | null {
  const [first, second, third] = bytes
  if (first === 0xef && second === 0xbb && third === 0xbf) return "utf-8"
  if (first === 0xff && second === 0xfe) return "utf-16le"
  if (first === 0xfe && second === 0xff) return "utf-16be"
  let isAscii = true
  const end = Math.min(bytes.length, CHECKED_BYTES)
  let at = 0
  while (at < end) {
    const length = utf8Length(bytes, at, bytes.length)
    // A character that the loaded part cuts in half is not an error.
    if (length === 0) return bytes.length - at < 4 && !isAscii ? "utf-8" : null
    if (length > 1) isAscii = false
    at += length
  }
  return isAscii ? null : "utf-8"
}

/**
 * Compares what a message says about its character set with what its bytes look like. Neither one is
 * corrected: the view shows both.
 */
export function charsetFacts(
  contentType: string | null,
  body: Uint8Array
): CharsetFacts {
  const declared = declaredCharset(contentType)
  const detected = detect(body)
  const known = declared === null ? null : charsetNamed(declared)
  return { declared, detected, suggested: known ?? detected ?? "utf-8" }
}
