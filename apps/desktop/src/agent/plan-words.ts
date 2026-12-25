import { a } from "@/messages/agent"

import { cost, readCount, whole } from "./format.ts"
import {
  changesOf,
  type DraftStep,
  MOST,
  type PlanDraft,
  type PlanProblem,
} from "./plan-draft.ts"
import type { Budget, Plan } from "./source.ts"

/** Writes the budget as one line. */
export function budgetText(budget: Budget): string {
  const values = {
    requests: whole(budget.requests),
    minutes: whole(budget.minutes),
  }
  return budget.cost === null
    ? a("plan.budgetText", values)
    : a("plan.budgetCost", { ...values, cost: cost(budget.cost) })
}

/** Writes how many requests a step may send. */
export function requestsText(count: number): string {
  return count === 0
    ? a("plan.stepNoRequests")
    : a("plan.stepRequests", { count: whole(count) })
}

/**
 * Lists each change on a line of its own.
 *
 * The lines hold words of the agent, so they are shown like every other text of a model.
 */
export function wordsOf(plan: Plan, draft: PlanDraft): string[] {
  const { steps, removed, hasBudget } = changesOf(plan, draft)
  const lines = draft.steps.flatMap(
    ({ key, text, requests, targets }, index) => {
      const change = steps.get(key)
      if (!change) return []
      if (change.isAdded) return [a("plan.word.added", { step: text })]
      const { hasText, hasRequests, hasTargets, isMoved } = change
      return [
        hasText && a("plan.word.text", { step: text }),
        hasRequests && a("plan.word.requests", { step: text, count: requests }),
        hasTargets &&
          a("plan.word.targets", {
            step: text,
            targets: targets.split("\n").join(", "),
          }),
        isMoved && a("plan.word.moved", { step: text, place: index + 1 }),
      ].filter((line) => line !== false)
    }
  )
  for (const { text } of removed) {
    lines.push(a("plan.word.removed", { step: text.untrusted_content }))
  }
  if (hasBudget) {
    lines.push(
      a("plan.word.budget", {
        budget: [
          `${draft.requests} ${a("plan.requests")}`,
          `${draft.minutes} ${a("plan.minutes")}`,
          ...(plan.budget.cost && draft.cost !== null
            ? [`${draft.cost} ${plan.budget.cost.currency}`]
            : []),
        ].join(", "),
      })
    )
  }
  return lines
}

/** Says what is missing before the plan can be approved. */
export function problemText(problem: PlanProblem): string {
  switch (problem.kind) {
    case "no_steps":
      return a("plan.problem.noSteps")
    case "text":
      return a("plan.problem.text", {
        step: problem.step,
        most: whole(MOST.length),
      })
    case "requests":
      return a("plan.problem.requests", {
        step: problem.step,
        most: whole(MOST.requests),
      })
    case "targets":
      return a("plan.problem.targets", {
        step: problem.step,
        most: MOST.targets,
      })
    case "budget_requests":
      return a("plan.problem.budgetRequests", { most: whole(MOST.requests) })
    case "budget_minutes":
      return a("plan.problem.budgetMinutes", { most: whole(MOST.minutes) })
    case "budget_cost":
      return a("plan.problem.budgetCost", { most: whole(MOST.cost) })
  }
}

/** Adds up what the steps may send. A step with an unreadable number counts as nothing. */
export const requestsOf = (steps: readonly DraftStep[]): number =>
  steps.reduce(
    (sum, { requests }) => sum + (readCount(requests, MOST.requests, 0) ?? 0),
    0
  )
