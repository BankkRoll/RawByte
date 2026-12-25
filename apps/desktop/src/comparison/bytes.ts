/** Largest part of each value that is compared, in bytes. */
export const COMPARED_BYTES = 4_194_304

/** Bytes compared between two turns of the window. */
const STEP = 65_536

/** Returns the first place where two byte strings differ, or null when they are equal. */
export function firstDifference(
  first: Uint8Array,
  second: Uint8Array
): number | null {
  return nextDifference(first, second, 0)
}

/** Returns the first place from `start` on where two byte strings differ, or null without one. */
export function nextDifference(
  first: Uint8Array,
  second: Uint8Array,
  start: number
): number | null {
  const shorter = Math.min(first.length, second.length)
  for (let index = start; index < shorter; index += 1) {
    if (first[index] !== second[index]) return index
  }
  return first.length !== second.length && start < longest(first, second)
    ? Math.max(shorter, start)
    : null
}

const longest = (first: Uint8Array, second: Uint8Array) =>
  Math.max(first.length, second.length)

/** What two byte strings have in common, place by place. */
export type ByteComparison = {
  /** Places with another byte, and places that only one of them has. */
  count: number
  first: number | null
}

/** Counts the places where two byte strings differ. */
export function* compareBytes(
  first: Uint8Array,
  second: Uint8Array
): Generator<undefined, ByteComparison> {
  const shorter = Math.min(first.length, second.length)
  let count = longest(first, second) - shorter
  for (let start = 0; start < shorter; start += STEP) {
    const end = Math.min(shorter, start + STEP)
    for (let index = start; index < end; index += 1) {
      if (first[index] !== second[index]) count += 1
    }
    yield
  }
  return { count, first: firstDifference(first, second) }
}
