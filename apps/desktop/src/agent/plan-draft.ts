/**
 * The changes that a person makes to a plan before approving it.
 *
 * Responsibilities: hold the plan as it is on screen, say what differs from the agent's version, and
 * build exactly what is approved. A step that nobody touched is passed on byte for byte.
 */
import { copyableCode } from "@rawbyte/ui/lib/prose"

import { readCount } from "./format.ts"
import type { ApprovedStep, Budget, Plan, PlanStep } from "./source.ts"

/** The largest values that a plan takes. */
export const MOST = {
  requests: 100_000,
  minutes: 1_440,
  cost: 10_000,
  steps: 50,
  targets: 50,
  /** Characters of one step or target. */
  length: 2_000,
} as const

/** One step while it can be changed. */
export type DraftStep = {
  /** Stays the same while the step moves. */
  key: string
  /** The agent's step, or null for one that the person added. */
  from: PlanStep | null
  text: string
  /** As typed. */
  requests: string
  /** One per line. */
  targets: string
}

/** A plan as it is on screen. Numbers are as typed. */
export type PlanDraft = {
  steps: readonly DraftStep[]
  requests: string
  minutes: string
  /** Null when the agent's plan has no limit for the cost. */
  cost: string | null
}

/** What differs in one step. */
export type StepChange = {
  isAdded: boolean
  isMoved: boolean
  hasText: boolean
  hasRequests: boolean
  hasTargets: boolean
}

/** What differs from the agent's version. */
export type PlanChanges = {
  /** Only steps with a difference, by key. */
  steps: ReadonlyMap<string, StepChange>
  removed: readonly PlanStep[]
  hasBudget: boolean
  count: number
}

/** What keeps a plan from being approved. `step` is counted from one. */
export type PlanProblem =
  | { kind: "no_steps" }
  | { kind: "text"; step: number }
  | { kind: "requests"; step: number }
  | { kind: "targets"; step: number }
  | { kind: "budget_requests" }
  | { kind: "budget_minutes" }
  | { kind: "budget_cost" }

const linesOf = (targets: PlanStep["targets"]) =>
  targets.map((target) => target.untrusted_content).join("\n")

/** Copies one step of the agent. */
export const draftStep = (from: PlanStep): DraftStep => ({
  key: from.id,
  from,
  text: from.text.untrusted_content,
  requests: String(from.requests),
  targets: linesOf(from.targets),
})

/** Copies the agent's plan, so that it can be changed. */
export function draftOf({ steps, budget }: Plan): PlanDraft {
  return {
    steps: steps.map(draftStep),
    requests: String(budget.requests),
    minutes: String(budget.minutes),
    cost: budget.cost && String(budget.cost.amount),
  }
}

/**
 * Names the content of a plan. Two plans with the same name ask for the same thing.
 *
 * It holds more than the version, so that content that changes under an old number is noticed too.
 */
export function contentOf({ version, goal, steps, stop_when, budget }: Plan) {
  return JSON.stringify([
    version,
    goal,
    steps.map(({ id, text, requests, targets }) => [
      id,
      text,
      requests,
      targets,
    ]),
    stop_when,
    budget,
  ])
}

/**
 * Prepares text for a field, where hidden characters could not be seen.
 *
 * SECURITY: a person approves what is on the screen, so a field never holds anything else.
 */
export function visibleText(text: string): string {
  return text
    .split("\n")
    .map((line) => copyableCode(line))
    .join("\n")
}

/** Prepares a step for its fields. A target that holds a line break must not become two. */
export function openStep(step: DraftStep): DraftStep {
  const { from, text, targets } = step
  return {
    ...step,
    text: visibleText(text),
    targets:
      from !== null && targets === linesOf(from.targets)
        ? from.targets
            .map((target) =>
              visibleText(target.untrusted_content).replaceAll(/\s*\n\s*/g, " ")
            )
            .join("\n")
        : visibleText(targets),
  }
}

/** Moves a step by some places. A place outside the list changes nothing. */
export function moveStep(
  steps: readonly DraftStep[],
  key: string,
  by: number
): readonly DraftStep[] {
  const from = steps.findIndex((step) => step.key === key)
  const step = steps[from]
  const to = from + by
  if (!step || to < 0 || to >= steps.length) return steps
  return steps.toSpliced(from, 1).toSpliced(to, 0, step)
}

/** Puts a removed step back to where it was, as far as its neighbors are still there. */
export function restoreStep(
  steps: readonly DraftStep[],
  step: PlanStep,
  original: readonly PlanStep[]
): readonly DraftStep[] {
  const before = new Set(
    original.slice(0, original.indexOf(step)).map(({ id }) => id)
  )
  const place = steps.findLastIndex(({ from }) => from && before.has(from.id))
  return steps.toSpliced(place + 1, 0, draftStep(step))
}

/** Compares a draft with the agent's plan. */
export function changesOf(plan: Plan, draft: PlanDraft): PlanChanges {
  const kept = draft.steps.flatMap(({ from }) => (from ? [from.id] : []))
  const inPlace = longestInOrder(
    kept.map((id) => plan.steps.findIndex((step) => step.id === id))
  )
  const isStill = new Set([...inPlace].map((index) => kept[index]))
  const steps = new Map<string, StepChange>()
  for (const { key, from, text, requests, targets } of draft.steps) {
    const change = {
      isAdded: from === null,
      isMoved: from !== null && !isStill.has(from.id),
      hasText: from !== null && text !== from.text.untrusted_content,
      hasRequests:
        from !== null &&
        readCount(requests, MOST.requests, 0) !== from.requests,
      hasTargets: from !== null && targets !== linesOf(from.targets),
    }
    if (Object.values(change).includes(true)) steps.set(key, change)
  }
  const removed = plan.steps.filter(({ id }) => !kept.includes(id))
  const hasBudget =
    readCount(draft.requests, MOST.requests) !== plan.budget.requests ||
    readCount(draft.minutes, MOST.minutes) !== plan.budget.minutes ||
    (plan.budget.cost !== null &&
      readAmount(draft.cost ?? "") !== plan.budget.cost.amount)
  return {
    steps,
    removed,
    hasBudget,
    count: steps.size + removed.length + (hasBudget ? 1 : 0),
  }
}

/** Returns the places of the largest group that kept its order, so that only the others moved. */
function longestInOrder(places: readonly number[]): ReadonlySet<number> {
  const lengths: number[] = []
  const previous: number[] = []
  let last = -1
  places.forEach((place, index) => {
    lengths[index] = 1
    previous[index] = -1
    for (let other = 0; other < index; other += 1) {
      const length = (lengths[other] ?? 0) + 1
      if ((places[other] ?? 0) < place && length > (lengths[index] ?? 0)) {
        lengths[index] = length
        previous[index] = other
      }
    }
    if (last < 0 || (lengths[index] ?? 0) > (lengths[last] ?? 0)) last = index
  })
  const found = new Set<number>()
  for (let at = last; at >= 0; at = previous[at] ?? -1) found.add(at)
  return found
}

/** Builds exactly what the person approves, or says what is missing. */
export function finishPlan(
  plan: Plan,
  draft: PlanDraft
):
  | { steps: ApprovedStep[]; budget: Budget; problem: null }
  | { problem: PlanProblem } {
  if (draft.steps.length === 0) return { problem: { kind: "no_steps" } }
  const steps: ApprovedStep[] = []
  for (const [index, { from, ...step }] of draft.steps.entries()) {
    const place = index + 1
    const requests = readCount(step.requests, MOST.requests, 0)
    const isTouched = from === null || step.targets !== linesOf(from.targets)
    const targets = isTouched
      ? step.targets
          .split("\n")
          .map((line) => line.trim())
          .filter((line) => line !== "")
      : from.targets.map((target) => target.untrusted_content)
    if (step.text.trim() === "" || step.text.length > MOST.length) {
      return { problem: { kind: "text", step: place } }
    }
    if (requests === null) return { problem: { kind: "requests", step: place } }
    if (
      targets.length > MOST.targets ||
      targets.some((target) => target.length > MOST.length) ||
      (requests > 0 && targets.length === 0)
    ) {
      return { problem: { kind: "targets", step: place } }
    }
    steps.push({ id: from?.id ?? null, text: step.text, requests, targets })
  }
  const requests = readCount(draft.requests, MOST.requests)
  if (requests === null) return { problem: { kind: "budget_requests" } }
  const minutes = readCount(draft.minutes, MOST.minutes)
  if (minutes === null) return { problem: { kind: "budget_minutes" } }
  const { cost } = plan.budget
  if (cost === null)
    return { steps, budget: { requests, minutes, cost }, problem: null }
  const amount =
    draft.cost === String(cost.amount)
      ? cost.amount
      : readAmount(draft.cost ?? "")
  if (amount === null) return { problem: { kind: "budget_cost" } }
  return {
    steps,
    budget: { requests, minutes, cost: { ...cost, amount } },
    problem: null,
  }
}

/** Reads an amount of money above zero, or returns null. */
function readAmount(text: string): number | null {
  if (!/^\d{1,6}(?:\.\d{1,4})?$/.test(text.trim())) return null
  const amount = Number.parseFloat(text)
  return amount > 0 && amount <= MOST.cost ? amount : null
}
