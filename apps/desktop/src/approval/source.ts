/**
 * What an approval asks, and how a person answers it.
 *
 * SECURITY: the engine writes the question. Values of others come as parts of their own, so that
 * they are drawn as plain text and apart from the words of the engine. An answer names the
 * fingerprint of exactly the question that was on screen, and the engine refuses any other.
 */

/** Milliseconds since 1970 in UTC. */
export type Time = number

/** How far a yes reaches: once, all of this kind in this run, or all of it in the project. */
export type Choice = "once" | "this_run" | { project_until: Time }

/** A piece of a value. `code` stands for a character that would be invisible or move others. */
export interface Part {
  kind: "text" | "code" | "time"
  text: string
}

/** A named value. Without any part it is empty. */
export interface Fact {
  label: string
  value: Part[]
}

/** A change of one setting. Null stands for a side without a value. */
export interface Change {
  label: string
  before: Part[] | null
  after: Part[] | null
  /** What the new value opens. */
  opens: Part[] | null
}

/** Everything that a person has to see before one choice. */
export interface ApprovalQuestion {
  id: string
  /** What a yes to this question means. */
  choice: Choice
  heading: string
  sentence: string
  is_high_risk: boolean
  cautions: string[]
  /** What the engine itself says about the action. */
  facts: Fact[]
  /** Values that others chose, such as the name of an outside tool or a target. */
  contents: Fact[]
  changes: Change[]
  /** What "all of this kind" covers. */
  rule: string | null
  /** More sentences of the engine, such as that it cannot be undone. */
  notes: string[]
  /** What the person states by allowing it. */
  pledge: string | null
  /** The words on the button that allows. */
  allow: string
  /** The words on the button that refuses. */
  refuse: string
  /** When the answer becomes no by itself. */
  ends: Time
  /** Names exactly this question for exactly this choice. */
  fingerprint: string
}

/** An approval that waits. Its text is read apart, for each choice. */
export interface OpenApproval {
  id: `apr_${string}`
  /** The engine's own description of the action, for lists and for a screen reader. */
  sentence: string
  /** What may be chosen. The first one is shown first. */
  choices: readonly [Choice, ...Choice[]]
}

/** A person's answer. */
export type ApprovalAnswer =
  | { choice: Choice; fingerprint: string }
  | { choice: "deny"; message: string | null }

/** Reads and answers approvals of every kind. */
export interface ApprovalSource {
  /** @throws An {@link ApprovalError} when it has ended. */
  question: (id: string, choice: Choice) => Promise<ApprovalQuestion>
  /** @throws An {@link ApprovalError} when it has changed or ended. */
  answer: (id: string, answer: ApprovalAnswer) => Promise<void>
}

/** Why an approval could not be read or answered. */
export class ApprovalError extends Error {
  override readonly name = "ApprovalError"
  /**
   * `changed` means that the question has to be read again, and `denied` that the person refused the
   * action behind it.
   */
  readonly kind: "changed" | "ended" | "denied" | "failed"

  constructor(kind: ApprovalError["kind"], reason: string) {
    super(reason)
    this.kind = kind
  }
}

/** Whether two choices reach equally far. */
export function isSameChoice(one: Choice, other: Choice): boolean {
  return typeof one === "object" && typeof other === "object"
    ? one.project_until === other.project_until
    : one === other
}
