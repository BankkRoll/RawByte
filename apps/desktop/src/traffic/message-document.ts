/**
 * Reads messages in parts, however large they are.
 *
 * Responsibilities: join the head and the body into one range of bytes, load one part of it at a
 * time, and say when something is missing. A part ends where a character ends, so no character is
 * cut in half between two parts.
 */
import type { Bytes, MessageOutput, SideInput } from "@rawbyte/protocol"
import type { Charset, MessageText } from "@rawbyte/ui/lib/message-lines"

import { bytesOf, joinBytes } from "./format/bytes.ts"
import {
  type ExchangeId,
  MAX_PART_BYTES,
  type TrafficSource,
} from "./source.ts"

/** Size of one part of a message on screen. */
export const PART_BYTES = 1_048_576

/** Bytes read from a body. */
export type BodyBytes = {
  bytes: Uint8Array
  /** Whether the body continues after them. */
  hasMore: boolean
  /** Whether decoding failed somewhere. */
  isDamaged: boolean
}

/** A message that can be read in parts. */
export type MessageDocument = {
  head: Uint8Array
  /** Size of the body, or null when nobody knows it before the end is read. */
  bodySize: number | null
  readBody: (
    offset: number,
    length: number,
    signal: AbortSignal
  ) => Promise<BodyBytes>
}

/** One loaded part. */
export type MessagePart = {
  message: MessageText
  /** Place of the first byte in the whole message. */
  start: number
  hasMore: boolean
  isDamaged: boolean
}

/** Turns the engine's form of bytes back into bytes. */
export function readBytes({ encoding, text }: Bytes): Uint8Array {
  if (encoding === "text") return bytesOf(text)
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes
}

/** Opens a stored message, with its body as stored or decoded. */
export function storedDocument(
  source: TrafficSource,
  id: ExchangeId,
  side: SideInput,
  message: MessageOutput,
  isDecoded: boolean
): MessageDocument {
  return {
    head: readBytes(message.head.untrusted_content),
    bodySize: isDecoded ? null : message.body_size,
    readBody: async (offset, length, signal) => {
      const pieces: Uint8Array[] = []
      let at = offset
      const end = offset + length
      let hasMore = true
      let isDamaged = false
      while (at < end && hasMore) {
        const part = await source.read(
          id,
          {
            side,
            decoded: isDecoded,
            offset: at,
            length: Math.min(MAX_PART_BYTES, end - at),
          },
          signal
        )
        const bytes = readBytes(part.content.untrusted_content)
        pieces.push(bytes)
        at += bytes.length
        isDamaged ||= part.damaged
        // A source that says "more" without giving any would keep this loop running.
        hasMore = part.more && bytes.length > 0
      }
      return { bytes: joinBytes(pieces), hasMore, isDamaged }
    },
  }
}

/** Opens a message that is already in memory. */
export function memoryDocument(
  head: Uint8Array,
  body: Uint8Array
): MessageDocument {
  return {
    head,
    bodySize: body.length,
    readBody: (offset, length) =>
      Promise.resolve({
        bytes: body.subarray(offset, offset + length),
        hasMore: offset + length < body.length,
        isDamaged: false,
      }),
  }
}

/** Longest rest of a character that can stand behind the edge of a part. */
const EDGE = 3

/** Counts the bytes at a place that still belong to the character before it. */
function restOfCharacter(
  bytes: Uint8Array,
  at: number,
  placeInBody: number,
  charset: Charset
): number {
  if (charset.startsWith("utf-16")) return placeInBody % 2 === 0 ? 0 : 1
  if (charset !== "utf-8") return 0
  let count = 0
  while (count < EDGE && ((bytes[at + count] ?? 0) & 0xc0) === 0x80) count += 1
  return count
}

/**
 * Loads one part of a message.
 *
 * @param index Number of the part, counted from zero.
 */
export async function loadPart(
  document: MessageDocument,
  index: number,
  charset: Charset,
  signal: AbortSignal
): Promise<MessagePart> {
  const { head } = document
  const from = index * PART_BYTES
  const to = from + PART_BYTES
  const headPart = head.subarray(from, to + EDGE)
  const bodyFrom = Math.max(0, from - head.length)
  const bodyLength = Math.max(0, to + EDGE - head.length - bodyFrom)
  const body = await document.readBody(bodyFrom, bodyLength, signal)
  const bytes =
    headPart.length === 0 ? body.bytes : joinBytes([headPart, body.bytes])
  const skipped =
    index === 0 ? 0 : restOfCharacter(bytes, 0, from - head.length, charset)
  const isLast = bytes.length <= PART_BYTES
  const added = isLast
    ? 0
    : restOfCharacter(bytes, PART_BYTES, to - head.length, charset)
  const end = Math.min(bytes.length, PART_BYTES + added)
  return {
    message: {
      bytes: bytes.subarray(skipped, end),
      headLength: Math.max(0, headPart.length - skipped),
      charset,
    },
    start: from + skipped,
    hasMore: end < bytes.length || body.hasMore,
    isDamaged: body.isDamaged,
  }
}
