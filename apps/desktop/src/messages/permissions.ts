import { fill } from "./fill.ts"

/** English text about permissions, in the chat and in the settings. */
const permissionText = {
  "standard.name": "Standard mode",
  "standard.text":
    "What the agent may do in a new conversation. Each conversation can have another mode.",
  "standard.failed": "The mode was not saved. Try again.",
  "standard.unused":
    "Not used yet: your choice is saved, but the agent has no conversations that follow it.",

  "always.title": "Always asks",
  "always.text":
    "These ask in every mode, also inside an approved plan. This cannot be switched off.",
  "always.controls": "Changing scope, limits or permissions",
  "always.controlsText":
    "Asks each time. It has no \u201call of this kind\u201d.",
  "always.delete": "Deleting for good",
  "always.deleteText":
    "Asks each time. It has no \u201call of this kind\u201d.",
  "always.secret": "Revealing a secret",
  "always.secretText":
    "The same secret can be allowed again, at most 10 times in one run.",
  "always.risk": "Running a high-risk check",
  "always.riskText":
    "Exactly the same action can be allowed again, at most 10 times in one run.",

  "rules.title": "Active rules",
  "rules.none": "No rules. Allowing all of a kind adds one here.",
  "rules.holder": "For {holder}",
  "rules.where": "Where: ",
  "rules.endsWithRun": "Ends with this run",
  "rules.ends": "Ends {time}",
  "rules.uses": "Times used: {count}",
  "rules.usesOf": "Used {used} of {most} times, {left} left",
  "rules.revoke": "Revoke",
  "rules.revokeLabel": "Revoke: {rule}",
  "rules.revokeAll": "Revoke all",
  "rules.revoked": "Revoked. Its actions ask again.",
  "rules.revokedAll": "Every rule is revoked. Their actions ask again.",
  "rules.failed": "Nothing was revoked. {reason}",

  "clients.title": "Connected tools",
  "clients.none": "No outside tool is connected.",
  "clients.unavailable": "The engine does not tell which tools are connected.",
  "clients.since": "Connected since {time}",

  "answers.title": "Latest answers",
  "answers.none": "No answers in this project.",
  "answers.for": "{sentence} For {requester}.",

  "needsEngine.title": "The engine is not connected",
  "needsEngine.text":
    "Active rules, connected tools and the latest answers appear when it is.",
  "needsProject.title": "No project is open",
  "needsProject.text":
    "Rules and answers belong to a project. Open one to see them.",
  loading: "Loading",
  loadFailed: "This could not be read. {reason}",
  tryAgain: "Try again",
  manage: "All permissions",
} as const

/** Names one text about permissions. */
export type PermissionTextKey = keyof typeof permissionText

/**
 * Returns text about permissions.
 *
 * @example p("rules.holder", { holder: "Rawbyte agent" })
 */
export function p(
  key: PermissionTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(permissionText[key], values)
}
