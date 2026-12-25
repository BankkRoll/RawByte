/** Reads the start line and headers of a stored message without changing a byte. */
import { textOf } from "./bytes.ts"

/** One header line. The name and value come from the target. */
export type Header = {
  name: string
  value: string
  /** The exact bytes of the line, without its end. */
  line: Uint8Array
}

/** The start of a message. */
export type Head = {
  /** First line, such as `GET / HTTP/1.1`. */
  start: string
  headers: readonly Header[]
}

const LINE_FEED = 0x0a
const COLON = 0x3a

/** Reads a head. A line without a colon becomes a header with an empty name. */
export function readHead(bytes: Uint8Array): Head {
  const lines: Uint8Array[] = []
  let at = 0
  while (at < bytes.length) {
    const found = bytes.indexOf(LINE_FEED, at)
    const next = found < 0 ? bytes.length : found
    const end = next > at && bytes[next - 1] === 0x0d ? next - 1 : next
    if (end > at) lines.push(bytes.subarray(at, end))
    at = next + 1
  }
  const [start, ...rest] = lines
  return {
    start: start ? textOf(start) : "",
    headers: rest.map((line) => {
      // The colon of an HTTP/2 name such as `:path` belongs to the name.
      const colon = line.indexOf(COLON, 1)
      return {
        name: colon < 0 ? "" : textOf(line.subarray(0, colon)),
        value: textOf(colon < 0 ? line : line.subarray(colon + 1)).trim(),
        line,
      }
    }),
  }
}

/** Returns every value of a header, in order. Names are compared without case. */
export function valuesOf(head: Head, name: string): string[] {
  const wanted = name.toLowerCase()
  return head.headers
    .filter((header) => header.name.toLowerCase() === wanted)
    .map(({ value }) => value)
}

/** Lists the codings of a body in the order in which they were applied. */
export function codingsOf(head: Head): string[] {
  return ["content-encoding", "transfer-encoding"]
    .flatMap((name) => valuesOf(head, name))
    .flatMap((value) => value.split(","))
    .map((coding) => coding.trim().toLowerCase())
    .filter((coding) => coding !== "" && coding !== "identity")
}
