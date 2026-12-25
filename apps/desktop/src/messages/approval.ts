import { fill } from "./fill.ts"

/** English text around approvals that does not come from the engine. */
const approvalText = {
  loading: "Loading the question",
  loadFailed:
    "The question could not be shown, so nothing was allowed. {reason}",
  tryAgain: "Try again",
  mismatch: "The engine answered with another question.",
  what: "What",
  before: "Now",
  after: "After",
  none: "Nothing",
  empty: "Empty",
  contents: "Not written by Rawbyte. Shown exactly as it is.",
  rule: "Rule for \u201call of this kind\u201d",
  reach: "Holds for",
  "reach.run": "This run",
  "reach.project": "This project, until {time}",
  ends: "Open until",
  endsText: "{time}. After that, the answer is no.",
  moreBelow: "More below. Read to the end to allow it.",
  changed: "The question has changed. Read it again.",
  over: "The time is over. Nothing was allowed.",
  answerFailed: "Your answer did not arrive. {reason}",
  kind: "Allow all of this kind\u2026",
  onlyOnce: "Only this one\u2026",
  decline: "Decline",
  withMessage: "Decline with a message",
  message: "What should it do instead?",
  sendDecline: "Decline and send",

  "quit.heading": "Rawbyte asks",
  "quit.title": "Quit Rawbyte?",
  "quit.one": "1 task is still running. Quitting stops it.",
  "quit.many": "{count} tasks are still running. Quitting stops them.",
  "quit.stay": "Keep running",
  "quit.quit": "Quit",
} as const

/** Names one text around approvals. */
export type ApprovalTextKey = keyof typeof approvalText

/**
 * Returns text around approvals.
 *
 * @example q("reach.project", { time: "17:20" })
 */
export function q(
  key: ApprovalTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(approvalText[key], values)
}
