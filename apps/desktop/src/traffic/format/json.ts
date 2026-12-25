import { ByteWriter } from "./bytes.ts"
import { JsonScanner } from "./json-scanner.ts"

/** A formatted copy of a body. */
export type Formatted = {
  bytes: Uint8Array
  /** First byte of the input that did not fit the format. From there the input is unchanged. */
  brokenAt: number | null
}

/** Deeper levels are not indented further, so nesting cannot multiply the size of the output. */
const DEEPEST_INDENT = 32
const TOKENS_PER_STEP = 500

const OBJECT = 0x7b
const LINE_FEED = 0x0a
const SPACE = 0x20

/**
 * Puts every JSON value on its own line.
 *
 * Only the space between tokens changes. Each token is copied byte by byte.
 */
export function* formatJson(
  input: Uint8Array
): Generator<undefined, Formatted> {
  const scanner = new JsonScanner(input)
  const output = new ByteWriter()
  const open: number[] = []
  let expected: "value" | "first" | "key" | "colon" | "next" = "value"
  let count = 0

  const breakLine = () => {
    output.byte(LINE_FEED)
    output.fill(SPACE, 2 * Math.min(open.length, DEEPEST_INDENT))
  }
  const copy = () => output.copy(input, scanner.start, scanner.end)
  const isInObject = () => open.at(-1) === OBJECT
  const broken = (): Formatted => {
    if (output.length > 0) output.byte(LINE_FEED)
    output.copy(input, scanner.start, input.length)
    return { bytes: output.finish(), brokenAt: scanner.start }
  }

  for (;;) {
    count += 1
    if (count % TOKENS_PER_STEP === 0) yield
    const token = scanner.next()
    if (token === "end") {
      const isWhole = open.length === 0 && expected === "next"
      return isWhole
        ? { bytes: output.finish(), brokenAt: null }
        : { bytes: output.finish(), brokenAt: input.length }
    }
    if (token === "close") {
      const isEmpty = expected === "first"
      const opened = open.at(-1)
      const isPair = opened !== undefined && input[scanner.start] === opened + 2
      if (!isPair || (!isEmpty && expected !== "next")) return broken()
      open.pop()
      if (!isEmpty) breakLine()
      copy()
      expected = "next"
      continue
    }
    if (expected === "next") {
      if (token !== "comma" || open.length === 0) return broken()
      copy()
      expected = isInObject() ? "key" : "value"
      breakLine()
      continue
    }
    if (expected === "colon") {
      if (token !== "colon") return broken()
      copy()
      output.byte(SPACE)
      expected = "value"
      continue
    }
    const isFirst = expected === "first"
    if (expected === "key" || (isFirst && isInObject())) {
      if (token !== "string") return broken()
      if (isFirst) breakLine()
      copy()
      expected = "colon"
      continue
    }
    if (token === "comma" || token === "colon" || token === "broken") {
      return broken()
    }
    if (isFirst) breakLine()
    copy()
    if (token === "open") {
      open.push(input[scanner.start] ?? 0)
      expected = "first"
    } else expected = "next"
  }
}
