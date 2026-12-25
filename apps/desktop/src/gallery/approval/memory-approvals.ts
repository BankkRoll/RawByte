/** Approvals that live in memory, for the lab and the browser suite. */
import {
  type ApprovalAnswer,
  ApprovalError,
  type ApprovalQuestion,
  type ApprovalSource,
  type Choice,
  type OpenApproval,
} from "@/approval/source"

/** One made-up approval: how it is listed, and its question for a single yes. */
export type ApprovalSample = {
  approval: OpenApproval
  question: ApprovalQuestion
  /** The words of the rule for "all of this kind". */
  rule: string | null
}

/** The source with controls for tests. */
export type MemoryApprovals = ApprovalSource & {
  /** Opens an approval. */
  add: (sample: ApprovalSample) => void
  /** Changes what an open one asks, as when the action behind it changed. */
  change: (id: string, change: Partial<ApprovalQuestion>) => void
  /** Ends one without an answer. */
  end: (id: string) => void
  /** Makes the next reading or answer fail with this reason. */
  fail: (call: "question" | "answer", reason: string) => void
}

const gone = () => new ApprovalError("ended", "It has already ended.")

/**
 * Creates the source.
 *
 * @param onAnswered Hears every answer that was accepted, after the approval is gone.
 */
export function createMemoryApprovals(
  onAnswered: (sample: ApprovalSample, answer: ApprovalAnswer) => void
): MemoryApprovals {
  const open = new Map<string, ApprovalSample & { version: number }>()
  const faults = new Map<"question" | "answer", string>()
  const take = (call: "question" | "answer") => {
    const reason = faults.get(call)
    faults.delete(call)
    if (reason !== undefined) throw new ApprovalError("failed", reason)
  }
  const fingerprintOf = (id: string, version: number, choice: Choice) =>
    `${id} ${version} ${JSON.stringify(choice)}`

  return {
    add: (sample) => open.set(sample.approval.id, { ...sample, version: 1 }),
    change: (id, change) => {
      const old = open.get(id)
      if (!old) throw gone()
      open.set(id, {
        ...old,
        question: { ...old.question, ...change },
        version: old.version + 1,
      })
    },
    end: (id) => open.delete(id),
    fail: (call, reason) => faults.set(call, reason),
    question: async (id, choice) => {
      take("question")
      const found = open.get(id)
      if (!found) throw gone()
      return Promise.resolve({
        ...found.question,
        id,
        choice,
        ...(choice !== "once" && {
          rule: found.rule,
          allow: "Allow all of this kind",
        }),
        fingerprint: fingerprintOf(id, found.version, choice),
      })
    },
    answer: async (id, answer) => {
      take("answer")
      const found = open.get(id)
      if (!found) throw gone()
      if (
        answer.choice !== "deny" &&
        answer.fingerprint !== fingerprintOf(id, found.version, answer.choice)
      ) {
        throw new ApprovalError("changed", "The action has changed.")
      }
      open.delete(id)
      onAnswered(found, answer)
      return Promise.resolve()
    },
  }
}
