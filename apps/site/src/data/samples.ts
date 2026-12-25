/**
 * Output of Rawbyte's own code: the gate, the query parser and its fields, the transforms and the approval table.
 *
 * Never edit `samples.json` by hand. The pages only show it.
 */

import samples from "./samples.json"

/** How one check of the gate ended. */
export type Outcome = "passed" | "blocked" | "not_checked"

/** One check of the gate, as the gate reports it. */
export interface GateCheck {
  step: string
  outcome: Outcome
  rule: string | null
  address: string | null
  reason: string | null
}

/** Everything the gate says about one request. */
export interface GateRequest {
  url: string
  explanation: {
    target: string
    verdict: "allowed" | "blocked" | "unknown"
    checks: GateCheck[]
  }
}

/** What the approval table says about one situation in one mode. */
export type Approval =
  | "allow"
  | "ask"
  | "within_budget"
  | "in_plan"
  | "identity_in_plan"
  | "blocked"
  | "blocked_by_default"
  | "person_only"
  | "confirm_own"

/** How wide a rule may be that a person gives with "allow all of this kind". */
export type Breadth =
  "same_action" | "same_target" | "same_place" | "same_command"

/** One row of the approval table. */
export interface ApprovalRow {
  situation: string
  person: Approval
  watch: Approval
  ask: Approval
  auto_in_scope: Approval
  /** `null` when every action needs its own answer. */
  breadth: Breadth | null
  /** Whether a rule may last until a date, and not only for the run. */
  beyond_run: boolean
}

/** One query with its normal form, or with the mistake and a correction. */
export interface QuerySample {
  text: string
  formatted?: string
  start?: number
  end?: number
  message?: string
  fix?: string | null
}

/** One field of the query language. */
export interface QueryField {
  name: string
  value_type: { kind: string; detail?: unknown }
  is_list: boolean
  is_sortable: boolean
  /** Names of the areas, as the app shows them. */
  areas: string[]
  description: string
}

/** The whole file. */
export interface Samples {
  gate: {
    include: string[]
    exclude: string[]
    cases: { id: string; requests: GateRequest[] }[]
  }
  queries: QuerySample[]
  fields: QueryField[]
  transforms: {
    count: number
    chain: { input: string; outputs: { transform: string; output: string }[] }
    template: { text: string; shown: string }
  }
  approvals: ApprovalRow[]
}

/** The checked-in output. */
export const SAMPLES = samples as Samples
