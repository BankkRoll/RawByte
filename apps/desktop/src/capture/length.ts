/** Finds a `Content-Length` that no longer fits the body after an edit. */
import { joinBytes, bytesOf } from "@/traffic/format/bytes"

/** Heads above this are not searched. */
const MAX_HEAD_BYTES = 262_144

/** Reads one character for each byte, so that places in the text are places in the bytes. */
const LATIN = new TextDecoder("latin1")

/** A length that the head promises and the body does not have. */
export type WrongLength = {
  declared: string
  actual: number
  /** The message with the right length and no other change. */
  fixed: Uint8Array
}

/**
 * Compares the only `Content-Length` of a message with its body.
 *
 * @returns Null when it fits, or when the head does not say one clear length. Repeated or broken
 *   lengths are left alone, because they are often the point of a test.
 */
export function wrongLength(bytes: Uint8Array): WrongLength | null {
  const text = LATIN.decode(bytes.subarray(0, MAX_HEAD_BYTES))
  const end = /\r?\n\r?\n/.exec(text)
  if (!end) return null
  const head = text.slice(0, end.index)
  const found = [
    ...head.matchAll(/\ncontent-length:[ \t]*(\d+)[ \t]*(?=\r?\n|$)/gi),
  ]
  const [only] = found
  if (!only?.[1] || found.length > 1) return null
  if (
    /\n(content-length|transfer-encoding)[ \t]+:|\ntransfer-encoding:/i.test(
      head
    )
  ) {
    return null
  }
  const declared = only[1]
  const actual = bytes.length - end.index - end[0].length
  if (Number(declared) === actual) return null
  const start = only.index + only[0].indexOf(declared)
  return {
    declared,
    actual,
    fixed: joinBytes([
      bytes.subarray(0, start),
      bytesOf(String(actual)),
      bytes.subarray(start + declared.length),
    ]),
  }
}
