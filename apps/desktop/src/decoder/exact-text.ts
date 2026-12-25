/**
 * Keeps every carriage return of text that is edited in a text field.
 *
 * A text field turns each CR and CRLF into LF. An HTTP message that passes through one would come out
 * changed, so the exact text lives beside the field and each edit is applied to it.
 */

/** Whether every character of a text is whole. Half of one could not be written as bytes. */
export function isWellFormed(text: string): boolean {
  return !/[\ud800-\udfff]/u.test(text)
}

/** Writes text the way a text field holds it. */
export function fieldText(exact: string): string {
  return exact.replace(/\r\n?/g, "\n")
}

/** Counts the carriage returns. */
export function countReturns(text: string): number {
  let count = 0
  for (let at = text.indexOf("\r"); at >= 0; at = text.indexOf("\r", at + 1)) {
    count += 1
  }
  return count
}

/** Finds the place in the exact text that belongs to a place in the field. */
export function exactPlace(exact: string, place: number): number {
  let at = 0
  for (let shown = 0; shown < place && at < exact.length; shown += 1) {
    at += exact[at] === "\r" && exact[at + 1] === "\n" ? 2 : 1
  }
  return at
}

/** Replaces a range of the field in the exact text. */
export function spliceExact(
  exact: string,
  start: number,
  end: number,
  added: string
): string {
  return (
    exact.slice(0, exactPlace(exact, start)) +
    added +
    exact.slice(exactPlace(exact, end))
  )
}

/**
 * Applies an edit of the field to the exact text.
 *
 * @param exact The text before the edit.
 * @param next What the field holds now.
 * @param caret Place of the caret in the field, which stands behind what was typed. It tells equal
 *   line ends apart.
 */
export function editExact(exact: string, next: string, caret: number): string {
  const before = fieldText(exact)
  if (before === next) return exact
  const most = Math.min(before.length, next.length)
  let tail = 0
  const tailLimit = Math.min(most, Math.max(0, next.length - caret))
  while (tail < tailLimit && before.at(-1 - tail) === next.at(-1 - tail)) {
    tail += 1
  }
  let head = 0
  while (head < most - tail && before[head] === next[head]) head += 1
  while (tail < most - head && before.at(-1 - tail) === next.at(-1 - tail)) {
    tail += 1
  }
  return spliceExact(
    exact,
    head,
    before.length - tail,
    next.slice(head, next.length - tail)
  )
}
