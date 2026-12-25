/**
 * What the first start remembers, and how it is read back from a file that may be damaged.
 *
 * Responsibilities: the answers, the accepted versions of the documents, the current step, and
 * which steps there are. Nothing here knows where the state is stored.
 */
import type { AgentMode } from "@/agent/source"

/** The versions of the documents that a person has to accept: their effective dates. */
export const LEGAL = { terms: "2026-12-25", privacy: "2026-12-25" } as const

/** The longest name that the AI is told. */
export const MAX_NAME = 40

/** The ways to connect an AI, in the order in which they are offered. */
export const AI_CHOICES = [
  "later",
  "api_key",
  "local",
  "claude_code",
  "codex",
] as const

/** Names one way to connect an AI. */
export type AiChoice = (typeof AI_CHOICES)[number]

/** The permission modes that are offered. "Off" is the same as not connecting an AI. */
export const MODES = [
  "watch",
  "ask",
  "auto_in_scope",
] as const satisfies readonly AgentMode[]

/** Names one page of the first start. */
export type Step = "terms" | "you" | "ai" | "mode" | "ready"

/** What the person answered. */
export interface Answers {
  /** What the AI calls the person. Empty when they gave no name. */
  name: string
  ai: AiChoice
  /** The permission mode of a new conversation. */
  mode: (typeof MODES)[number]
}

/** Which documents were accepted, and when. It stays on this computer. */
export interface Acceptance {
  terms: string
  privacy: string
  /** In UTC, such as `2026-12-25T10:00:00.000Z`. */
  at: string
}

/** Everything that is stored. */
export interface WelcomeState {
  answers: Answers
  accepted: Acceptance | null
  step: Step
  /** Whether the last page was left once. Afterwards only changed documents are shown again. */
  isFinished: boolean
}

/** The state of a new installation. */
export const NEW_STATE: WelcomeState = {
  answers: { name: "", ai: "later", mode: "ask" },
  accepted: null,
  step: "terms",
  isFinished: false,
}

/**
 * Lists the pages for the answers so far. Without an AI there is nothing to permit.
 *
 * @example stepsFor({ name: "", ai: "later", mode: "ask" }) // ["terms", "you", "ai", "ready"]
 */
export function stepsFor({ ai }: Answers): readonly Step[] {
  return ai === "later"
    ? ["terms", "you", "ai", "ready"]
    : ["terms", "you", "ai", "mode", "ready"]
}

/** Whether the person accepted the documents in their current versions. */
export function hasAccepted({ accepted }: WelcomeState): boolean {
  return accepted?.terms === LEGAL.terms && accepted.privacy === LEGAL.privacy
}

/** Accepts the current documents. */
export function acceptance(now: Date): Acceptance {
  return { ...LEGAL, at: now.toISOString() }
}

/**
 * Makes one short line out of a name.
 *
 * SECURITY: the name becomes part of a prompt. Characters that are invisible or change the direction
 * of text could hide words in it from the person, so they are removed.
 */
export function cleanName(text: string): string {
  const line = text
    .replace(/[\p{Cf}\p{Cn}\p{Co}\p{Cs}\p{Default_Ignorable_Code_Point}]/gu, "")
    .replace(/[\p{Cc}\p{Zl}\p{Zp}\s]+/gu, " ")
    .trim()
  return Array.from(line).slice(0, MAX_NAME).join("").trim()
}

const isDate = (value: unknown): value is string =>
  typeof value === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value)

function parseAcceptance(read: (key: string) => unknown): Acceptance | null {
  const [terms, privacy, at] = [read("terms"), read("privacy"), read("at")]
  return isDate(terms) &&
    isDate(privacy) &&
    typeof at === "string" &&
    !Number.isNaN(Date.parse(at))
    ? { terms, privacy, at }
    : null
}

const reader =
  (value: unknown) =>
  (key: string): unknown =>
    typeof value === "object" && value !== null
      ? Object.getOwnPropertyDescriptor(value, key)?.value
      : undefined

/**
 * Reads a stored state. Every unknown or damaged part becomes that of a new installation, so damage
 * can only make Rawbyte ask again. It never counts as an acceptance.
 *
 * @param value Anything, such as parsed JSON.
 */
export function parseState(value: unknown): WelcomeState {
  const read = reader(value)
  const answer = reader(read("answers"))
  const name = answer("name")
  const fallback = NEW_STATE.answers
  const answers: Answers = {
    name: typeof name === "string" ? cleanName(name) : fallback.name,
    ai: AI_CHOICES.find((choice) => choice === answer("ai")) ?? fallback.ai,
    mode: MODES.find((mode) => mode === answer("mode")) ?? fallback.mode,
  }
  const state: WelcomeState = {
    answers,
    accepted: parseAcceptance(reader(read("accepted"))),
    step:
      stepsFor(answers).find((step) => step === read("step")) ?? NEW_STATE.step,
    isFinished: read("isFinished") === true,
  }
  return hasAccepted(state) ? state : { ...state, step: "terms" }
}
