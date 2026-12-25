/** Small tools for working on message bytes without turning them into text. */

const DECODER = new TextDecoder("utf-8", { ignoreBOM: true })
const STRICT = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })
const ENCODER = new TextEncoder()

/** Reads bytes as UTF-8. Broken bytes become U+FFFD, which `UntrustedText` marks. */
export function textOf(bytes: Uint8Array): string {
  return DECODER.decode(bytes)
}

/** Reads bytes as UTF-8, or returns null when that would change them. */
export function exactTextOf(bytes: Uint8Array): string | null {
  try {
    return STRICT.decode(bytes)
  } catch {
    return null
  }
}

/** Writes text as UTF-8. */
export function bytesOf(text: string): Uint8Array {
  return ENCODER.encode(text)
}

/** Joins pieces into one array. */
export function joinBytes(pieces: readonly Uint8Array[]): Uint8Array {
  const size = pieces.reduce((sum, { length }) => sum + length, 0)
  const joined = new Uint8Array(size)
  let at = 0
  for (const piece of pieces) {
    joined.set(piece, at)
    at += piece.length
  }
  return joined
}

/** Collects output of unknown size. */
export class ByteWriter {
  #bytes = new Uint8Array(4_096)
  #length = 0

  /** Bytes written so far. */
  get length(): number {
    return this.#length
  }

  /** Adds one byte. */
  byte(value: number): void {
    this.#reserve(1)
    this.#bytes[this.#length] = value
    this.#length += 1
  }

  /** Adds the same byte several times. */
  fill(value: number, count: number): void {
    this.#reserve(count)
    this.#bytes.fill(value, this.#length, this.#length + count)
    this.#length += count
  }

  /** Adds a copy of some bytes. */
  copy(source: Uint8Array, start: number, end: number): void {
    this.#reserve(end - start)
    this.#bytes.set(source.subarray(start, end), this.#length)
    this.#length += end - start
  }

  /** Returns everything written. */
  finish(): Uint8Array {
    return this.#bytes.slice(0, this.#length)
  }

  #reserve(count: number): void {
    const needed = this.#length + count
    if (needed <= this.#bytes.length) return
    const longer = new Uint8Array(Math.max(needed, this.#bytes.length * 2))
    longer.set(this.#bytes.subarray(0, this.#length))
    this.#bytes = longer
  }
}
