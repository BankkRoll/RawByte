import type { OpenApproval } from "@/approval/source"

import type { Question } from "./source.ts"

/** What waits for a person, and how many things wait in all. */
export type Waiting =
  | { kind: "approval"; value: OpenApproval; count: number }
  | { kind: "question"; value: Question; count: number }

/**
 * Returns the thing to answer now.
 *
 * What is already on screen stays until it is settled, so that nothing takes its place under a hand
 * or throws away a half-written answer. After that approvals come first, because they hold up an
 * action, and the oldest comes before the others.
 *
 * @param current The identifier of what is on screen.
 */
export function waitingNow(
  current: string | null,
  approvals: readonly OpenApproval[],
  questions: readonly Question[]
): Waiting | null {
  const count = approvals.length + questions.length
  const all: Waiting[] = [
    ...approvals.map((value) => ({ kind: "approval", value, count }) as const),
    ...questions.map((value) => ({ kind: "question", value, count }) as const),
  ]
  return all.find(({ value }) => value.id === current) ?? all[0] ?? null
}

/** Where a card stands in the conversation, and the share of the height that it may take. */
export type Place = { side: "top" | "bottom"; share: number }

/** The largest share, so that some of the conversation always stays readable. */
const MOST = 0.8

/**
 * Chooses the side of the conversation that is away from the pointer.
 *
 * SECURITY: a card that appears under the pointer would turn a click meant for the text into an
 * answer.
 *
 * @param pointer Where the pointer is, as a share of the height from the top. Null or a value
 *   outside 0 to 1 means that it is elsewhere.
 */
export function placeAwayFrom(pointer: number | null): Place {
  if (pointer === null || pointer < 0 || pointer > 1) {
    return { side: "bottom", share: MOST }
  }
  return pointer < 0.5
    ? { side: "bottom", share: Math.min(1 - pointer - 0.05, MOST) }
    : { side: "top", share: Math.min(pointer - 0.05, MOST) }
}
