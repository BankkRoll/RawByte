import type { ApprovalSource, OpenApproval } from "@/approval/source"

/** The questions of the open project that wait for the person. */
export interface ProjectQuestions extends ApprovalSource {
  /** Lists them, oldest first. */
  waiting: () => Promise<readonly OpenApproval[]>
  /** Hears when the list may have changed, until the returned function is called. */
  watch: (changed: () => void) => () => void
}
