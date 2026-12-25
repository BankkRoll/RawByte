import { ByteWriter } from "./bytes.ts"
import type { Formatted } from "./json.ts"

const AND = 0x26

/** One field of a form or query string, still encoded. */
export type FormField = { name: Uint8Array; value: Uint8Array }

/** Reads the fields of `application/x-www-form-urlencoded` data in order, repeated ones too. */
export function* formFields(
  bytes: Uint8Array
): Generator<FormField, undefined> {
  let at = 0
  while (at < bytes.length) {
    const and = bytes.indexOf(AND, at)
    const end = and < 0 ? bytes.length : and
    const field = bytes.subarray(at, end)
    const equals = field.indexOf(0x3d)
    if (field.length > 0) {
      yield {
        name: equals < 0 ? field : field.subarray(0, equals),
        value: equals < 0 ? field.subarray(0, 0) : field.subarray(equals + 1),
      }
    }
    at = end + 1
  }
  return undefined
}

const digitOf = (byte: number) => {
  if (byte >= 0x30 && byte <= 0x39) return byte - 0x30
  const lower = byte | 0x20
  return lower >= 0x61 && lower <= 0x66 ? lower - 0x57 : -1
}

/** Undoes percent encoding. An escape that is not valid stays as it is. */
export function decodeField(bytes: Uint8Array): Uint8Array {
  const output = new ByteWriter()
  for (let at = 0; at < bytes.length; at += 1) {
    const byte = bytes[at] ?? 0
    const high = byte === 0x25 ? digitOf(bytes[at + 1] ?? 0) : -1
    const low = byte === 0x25 ? digitOf(bytes[at + 2] ?? 0) : -1
    if (high >= 0 && low >= 0) {
      output.byte(high * 16 + low)
      at += 2
    } else output.byte(byte === 0x2b ? 0x20 : byte)
  }
  return output.finish()
}

/** Puts every field of a form on its own line. */
export function* formatForm(
  input: Uint8Array
): Generator<undefined, Formatted> {
  const output = new ByteWriter()
  let at = 0
  while (at < input.length) {
    yield
    const and = input.indexOf(AND, at)
    const end = and < 0 ? input.length : and + 1
    output.copy(input, at, end)
    if (and >= 0) output.byte(0x0a)
    at = end
  }
  return { bytes: output.finish(), brokenAt: null }
}
