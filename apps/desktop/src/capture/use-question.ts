import * as React from "react"

import type { ApprovalSource, OpenApproval } from "@/approval/source"

/** A question that belongs to the place where the person began the action. */
export type Question = {
  /** The open question, or null. */
  asked: OpenApproval["id"] | null
  /** Answers it. */
  approvals: ApprovalSource
  /** Runs an action that may ask. The question closes with it, however it ends. */
  ask: <Value>(
    work: (onAsked: (id: OpenApproval["id"]) => void) => Promise<Value>
  ) => Promise<Value>
}

/** Shows the question of an action in place until it is answered. */
export function useQuestion(source: ApprovalSource): Question {
  const [asked, setAsked] = React.useState<OpenApproval["id"] | null>(null)
  const approvals = React.useMemo<ApprovalSource>(
    () => ({
      question: (id, choice) => source.question(id, choice),
      answer: async (id, answer) => {
        await source.answer(id, answer)
        setAsked(null)
      },
    }),
    [source]
  )
  return {
    asked,
    approvals,
    ask: async (work) => {
      try {
        return await work(setAsked)
      } finally {
        setAsked(null)
      }
    },
  }
}
