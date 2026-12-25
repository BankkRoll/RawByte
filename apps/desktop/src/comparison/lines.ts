/**
 * Finds the lines that were added, removed or kept between two values.
 *
 * It is the algorithm of Myers: the time grows with the number of lines times the number of changes.
 * Both are limited, because either value may come from a target. Lines are compared byte by byte, so a
 * different line end or a broken character counts as a change.
 */

/** Most lines of each value. */
export const MAX_LINES = 200_000
/** Most changes that are looked for one by one. */
const MOST_CHANGES = 1_000
/** Equal lines that stay visible around a change. */
const CONTEXT = 3
const LINES_PER_STEP = 2_000
const LF = 0x0a

/** The lines of a value, as places in its bytes. Line `n` ends before the start of line `n + 1`. */
export type Lines = { bytes: Uint8Array; starts: number[]; isCut: boolean }

/** One row of the comparison. Lines are counted from zero. */
export type LineRow =
  | { kind: "same"; left: number; right: number }
  | { kind: "removed"; left: number; partner: number | null }
  | { kind: "added"; right: number; partner: number | null }
  /** Equal lines that are not listed. */
  | { kind: "gap"; count: number }

/** What differs between two values, line by line. */
export type LineComparison = {
  left: Lines
  right: Lines
  rows: LineRow[]
  added: number
  removed: number
  /** Whether a part with very many changes is listed as removed and added as a whole. */
  isRough: boolean
}

/** Returns one line without its line feed. */
export function lineAt({ bytes, starts }: Lines, index: number): Uint8Array {
  const next = starts[index + 1]
  return bytes.subarray(
    starts[index] ?? bytes.length,
    next === undefined ? bytes.length : next - 1
  )
}

function* splitLines(bytes: Uint8Array): Generator<undefined, Lines> {
  const starts = [0]
  let at = bytes.indexOf(LF)
  while (at >= 0) {
    if (starts.length >= MAX_LINES) {
      return { bytes: bytes.subarray(0, at), starts, isCut: true }
    }
    starts.push(at + 1)
    if (starts.length % LINES_PER_STEP === 0) yield
    at = bytes.indexOf(LF, at + 1)
  }
  return { bytes, starts, isCut: false }
}

/** Gives equal lines the same number. */
function* numberLines(
  lines: Lines,
  numbers: Map<string, number>
): Generator<undefined, Int32Array> {
  // Every byte becomes one character of its own, so different bytes never look the same.
  const decoder = new TextDecoder("latin1")
  const ids = new Int32Array(lines.starts.length)
  for (let index = 0; index < ids.length; index += 1) {
    if (index % LINES_PER_STEP === 0) yield
    const text = decoder.decode(lineAt(lines, index))
    const known = numbers.get(text) ?? numbers.size
    numbers.set(text, known)
    ids[index] = known
  }
  return ids
}

type Match = [left: number, right: number]

/** Finds the equal lines of the middle part, or null when it has too many changes. */
function* matchLines(
  left: Int32Array,
  right: Int32Array
): Generator<undefined, Match[] | null> {
  const [n, m] = [left.length, right.length]
  const most = Math.min(n + m, MOST_CHANGES)
  const offset = most + 1
  const furthest = new Int32Array(2 * most + 3)
  const history: Int32Array[] = []
  for (let changes = 0; changes <= most; changes += 1) {
    yield
    history.push(furthest.slice(offset - changes - 1, offset + changes + 2))
    for (let k = -changes; k <= changes; k += 2) {
      const below = furthest[offset + k + 1] ?? 0
      const before = furthest[offset + k - 1] ?? 0
      let x =
        k === -changes || (k !== changes && before < below) ? below : before + 1
      while (x < n && x - k < m && left[x] === right[x - k]) x += 1
      furthest[offset + k] = x
      if (x >= n && x - k >= m) return pathBack(history, n, m)
    }
  }
  return null
}

/** Follows the kept states from the end to the start and collects the equal lines. */
function pathBack(history: Int32Array[], n: number, m: number): Match[] {
  const matches: Match[] = []
  let [x, y] = [n, m]
  for (let changes = history.length - 1; changes >= 0; changes -= 1) {
    const state = history[changes]
    const at = (k: number) => state?.[k + changes + 1] ?? 0
    const k = x - y
    const fromBelow = k === -changes || (k !== changes && at(k - 1) < at(k + 1))
    const beforeK = fromBelow ? k + 1 : k - 1
    const beforeX = changes === 0 ? 0 : at(beforeK)
    const beforeY = changes === 0 ? 0 : beforeX - beforeK
    while (x > beforeX && y > beforeY) {
      x -= 1
      y -= 1
      matches.push([x, y])
    }
    x = beforeX
    y = beforeY
  }
  return matches.reverse()
}

/** Collects rows, and leaves out long runs of equal lines. */
class RowWriter {
  readonly rows: LineRow[] = []
  added = 0
  removed = 0
  #same: Match[] = []

  same(left: number, right: number): void {
    this.#same.push([left, right])
  }

  change(left: [number, number], right: [number, number]): void {
    const [removed, added] = [left[1] - left[0], right[1] - right[0]]
    if (removed + added === 0) return
    this.#flush(false)
    for (let index = 0; index < removed; index += 1) {
      this.rows.push({
        kind: "removed",
        left: left[0] + index,
        partner: index < added ? right[0] + index : null,
      })
    }
    for (let index = 0; index < added; index += 1) {
      this.rows.push({
        kind: "added",
        right: right[0] + index,
        partner: index < removed ? left[0] + index : null,
      })
    }
    this.removed += removed
    this.added += added
  }

  finish(): void {
    this.#flush(true)
  }

  #flush(isLast: boolean): void {
    const same = this.#same
    this.#same = []
    const before = this.rows.length === 0 ? 0 : CONTEXT
    const after = isLast ? 0 : CONTEXT
    const hidden = same.length - before - after
    same.forEach(([left, right], index) => {
      if (hidden > 1 && index >= before && index < before + hidden) {
        if (index === before) this.rows.push({ kind: "gap", count: hidden })
      } else this.rows.push({ kind: "same", left, right })
    })
  }
}

/** Compares two values line by line. */
export function* compareLines(
  first: Uint8Array,
  second: Uint8Array
): Generator<undefined, LineComparison> {
  const left = yield* splitLines(first)
  const right = yield* splitLines(second)
  const numbers = new Map<string, number>()
  const leftIds = yield* numberLines(left, numbers)
  const rightIds = yield* numberLines(right, numbers)

  const shorter = Math.min(leftIds.length, rightIds.length)
  let head = 0
  while (head < shorter && leftIds[head] === rightIds[head]) head += 1
  let tail = 0
  while (
    tail < shorter - head &&
    leftIds[leftIds.length - 1 - tail] === rightIds[rightIds.length - 1 - tail]
  ) {
    tail += 1
  }
  const leftEnd = leftIds.length - tail
  const rightEnd = rightIds.length - tail
  const matches = yield* matchLines(
    leftIds.subarray(head, leftEnd),
    rightIds.subarray(head, rightEnd)
  )

  const writer = new RowWriter()
  for (let index = 0; index < head; index += 1) writer.same(index, index)
  let [x, y] = [head, head]
  for (const [matchLeft, matchRight] of matches ?? []) {
    const [nextX, nextY] = [head + matchLeft, head + matchRight]
    writer.change([x, nextX], [y, nextY])
    writer.same(nextX, nextY)
    x = nextX + 1
    y = nextY + 1
  }
  writer.change([x, leftEnd], [y, rightEnd])
  for (let index = 0; index < tail; index += 1) {
    writer.same(leftEnd + index, rightEnd + index)
  }
  writer.finish()
  const { rows, added, removed } = writer
  return { left, right, rows, added, removed, isRough: matches === null }
}

/** A line in three parts: equal start, changed middle and equal end. */
export type LineParts = {
  /** Whether something before the first part is not shown. */
  isCutBefore: boolean
  before: Uint8Array
  changed: Uint8Array
  after: Uint8Array
  isCutAfter: boolean
}

const isRest = (byte: number | undefined) =>
  byte !== undefined && (byte & 0xc0) === 0x80

/** Finds the part of a line that its partner does not have, and keeps only its surroundings. */
export function changedPart(
  line: Uint8Array,
  partner: Uint8Array | null,
  reach: number
): LineParts {
  const shorter = Math.min(line.length, partner?.length ?? 0)
  let head = 0
  while (head < shorter && line[head] === partner?.[head]) head += 1
  // A character is never cut in half, because its halves would look like broken bytes.
  while (head > 0 && isRest(line[head])) head -= 1
  let tail = 0
  while (
    partner !== null &&
    tail < shorter - head &&
    line[line.length - 1 - tail] === partner[partner.length - 1 - tail]
  ) {
    tail += 1
  }
  while (tail > 0 && isRest(line[line.length - tail])) tail -= 1
  const end = line.length - tail
  let from = Math.max(0, head - reach)
  while (from > 0 && isRest(line[from])) from -= 1
  let until = Math.min(line.length, end + reach)
  while (until < line.length && isRest(line[until])) until += 1
  return {
    isCutBefore: from > 0,
    before: line.subarray(from, head),
    changed: line.subarray(head, end),
    after: line.subarray(end, until),
    isCutAfter: until < line.length,
  }
}
