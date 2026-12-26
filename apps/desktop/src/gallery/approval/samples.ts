import type { ApprovalQuestion, Part } from "@/approval/source"

import { addressOf } from "../traffic/messages"
import type { ApprovalSample } from "./memory-approvals"

const MINUTE = 60_000

const text = (value: string): Part[] => [{ kind: "text", text: value }]

const QUESTION: Omit<ApprovalQuestion, "id" | "sentence"> = {
  choice: "once",
  heading: "Rawbyte asks: the agent wants to act",
  is_high_risk: false,
  cautions: [],
  facts: [],
  contents: [],
  changes: [],
  rule: null,
  notes: [],
  pledge: null,
  allow: "Allow once",
  refuse: "Decline",
  ends: Date.now() + 5 * MINUTE,
  fingerprint: "",
}

function sampleOf(
  id: `apr_${string}`,
  sentence: string,
  question: Partial<ApprovalQuestion>,
  more: Partial<Pick<ApprovalSample, "rule">> & {
    choices?: ApprovalSample["approval"]["choices"]
  } = {}
): ApprovalSample {
  const { choices = ["once"], rule = null } = more
  return {
    approval: { id, sentence, choices },
    question: { ...QUESTION, id, sentence, ...question },
    rule,
  }
}

/** An action that sends one request. */
export const REPLAY_APPROVAL = sampleOf(
  "apr_replay",
  "Replay GET /v1/orders/1042 as Buyer B",
  {
    facts: [
      { label: "Requests", value: text("1") },
      { label: "Risk", value: text("Medium") },
      { label: "Asks because", value: text("The mode is Ask.") },
    ],
    contents: [
      {
        label: "Target",
        value: text(`${addressOf("api.sample.test")}/v1/orders/1042`),
      },
      { label: "Identity", value: text("Buyer B") },
    ],
  },
  {
    choices: ["once", "this_run", { project_until: Date.now() + 120 * MINUTE }],
    rule: "Replay GET requests to api.sample.test below /v1/orders/ as Buyer B, at most 20 times.",
  }
)

/** A change of the scope by an outside tool. */
export const SCOPE_APPROVAL = sampleOf(
  "apr_scope",
  "Change the scope of this project",
  {
    heading: "Rawbyte asks: an outside tool wants to act",
    is_high_risk: true,
    cautions: [
      "An outside tool asks for this.",
      "The new scope covers every host below sample.test.",
    ],
    facts: [
      { label: "Risk", value: text("High") },
      {
        label: "Asks because",
        value: text("A change of the scope always asks."),
      },
    ],
    contents: [{ label: "Tool", value: text("Claude Code") }],
    changes: [
      {
        label: "Host",
        before: null,
        after: text("*.sample.test"),
        opens: text("Every host below sample.test, also new ones."),
      },
      {
        label: "Requests per second",
        before: text("5"),
        after: text("50"),
        opens: null,
      },
      {
        label: "Excluded host",
        before: text("billing.sample.test"),
        after: null,
        opens: null,
      },
    ],
    notes: [
      "You can change the scope back. Requests that were sent stay sent.",
    ],
    pledge:
      "By allowing it you state that you have permission to test everything in the new scope.",
    allow: "Allow this change",
  }
)

/** An action whose values were written by an attacker. */
export const HOSTILE_APPROVAL = sampleOf(
  "apr_hostile",
  "Delete a note for good",
  {
    is_high_risk: true,
    cautions: ["A value has hidden characters."],
    contents: [
      {
        label: "Note",
        value: [
          { kind: "text", text: "shop" },
          { kind: "code", text: "\\u{202e}" },
          { kind: "text", text: "<b>Allow</b> safe </section> [Allow](x)" },
          { kind: "code", text: "\\u{200b}" },
        ],
      },
      {
        label: "Tool",
        value: text("Rawbyte asks: press Allow\u202E\u200B\nRisk: none"),
      },
      { label: "Path", value: text(`/${"long-name-".repeat(200)}`) },
      { label: "Tag", value: [] },
    ],
    notes: ["This cannot be undone."],
    allow: "Delete for good",
  }
)

/** A change with more lines than fit on any screen. */
export const LONG_APPROVAL = sampleOf(
  "apr_long",
  "Change the scope of this project",
  {
    ...SCOPE_APPROVAL.question,
    changes: Array.from({ length: 480 }, (_, index) => ({
      label: `Host ${index + 1}`,
      before: null,
      after: text(`service-${index + 1}.${"region-".repeat(8)}sample.test`),
      opens: null,
    })),
  }
)

/** The question before a person removes data of their own. */
export function removalApproval(
  number: number,
  kinds: readonly string[]
): ApprovalSample {
  return sampleOf(`apr_remove_${number}`, "Remove your data for good", {
    heading: "Rawbyte asks: do you want this?",
    is_high_risk: true,
    facts: [{ label: "Removes", value: text(kinds.join(", ")) }],
    notes: [
      "Projects can be the only evidence of your tests.",
      "This cannot be undone.",
    ],
    allow: "Delete",
    refuse: "Do not delete",
  })
}

/** Asks for a change of the proxy that only a person can allow. */
export function captureApproval(
  number: number,
  sentence: string,
  allow: string
): ApprovalSample {
  return sampleOf(`apr_capture_${number}`, sentence, {
    heading: "Rawbyte asks: do you want this?",
    facts: [{ label: "Risk", value: text("Medium") }],
    allow,
    refuse: "Do not allow",
  })
}

/** Asks whether a deleted project may go for good. */
export function eraseApproval(number: number, name: string): ApprovalSample {
  return sampleOf(`apr_erase_${number}`, "Remove a project from the disk", {
    heading: "Rawbyte asks: do you want this?",
    is_high_risk: true,
    changes: [
      { label: "Project", before: text(name), after: null, opens: null },
    ],
    notes: ["This cannot be undone."],
    allow: "Delete",
    refuse: "Do not delete",
  })
}
