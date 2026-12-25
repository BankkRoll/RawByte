/**
 * What the agent screens need from the engine.
 *
 * Responsibilities: the shapes of a conversation, its parts, models, permissions and questions, and the calls that change them. The interface keeps no copy of the rules: it shows what
 * the engine sends and passes on what the person decides.
 *
 * SECURITY: every `untrusted_content` was written by a model, a target or an outside client. Show it
 * only through `UntrustedText`, `UntrustedProse`, `Response` or `SafeCode`. Every other string is
 * written by Rawbyte itself.
 */
import type { Untrusted } from "@rawbyte/protocol"

import type { ApprovalSource, OpenApproval } from "@/approval/source"
import type { PermissionRule } from "@/permissions/source"

export type { Untrusted }

/** How much the agent may do without asking, in the engine's names. */
export type AgentMode = "off" | "watch" | "ask" | "auto_in_scope"

/** Identifies one conversation. */
export type ConversationId = `cnv_${string}`

/** Identifies one message. */
export type MessageId = `msg_${string}`

/** Milliseconds since 1970 in UTC. */
export type Time = number

// -----------------------------------------------------------------------------
// Conversations
// -----------------------------------------------------------------------------

/** One line of the history. */
export interface ConversationSummary {
  id: ConversationId
  /** From the person or the model, so it is shown as text only. */
  title: Untrusted<string>
  updated: Time
  messages: number
  /** Whether an answer is being written, or a person is needed. */
  activity: "idle" | "running" | "waiting"
  /** The conversation that this one was branched from. */
  parent: ConversationId | null
}

/** What the conversation is doing. */
export type RunState =
  | { kind: "idle" }
  | { kind: "running"; since: Time }
  /** Paused until a confirmation or a question is answered. */
  | { kind: "waiting" }
  | { kind: "stopping" }

/** Why no answer can be asked for now. Null when one can. */
export type Obstacle =
  | { kind: "no_model" }
  /** The model of this conversation cannot be reached. */
  | { kind: "offline"; provider: string }
  | {
      kind: "limit_reached"
      limit: "spending" | "tokens" | "requests" | "time"
      used: string
      allowed: string
    }
  /** The agent is switched off. */
  | { kind: "mode_off" }

/** A message that waits for its turn. */
export interface QueuedMessage {
  id: string
  text: string
  attachments: Attachment[]
}

/** How much room and money a conversation uses. */
export interface Usage {
  /** Tokens in the context of the next call. */
  context_used: number
  /** Null when the provider does not say. */
  context_size: number | null
  input: number
  output: number
  reasoning: number
  cached: number
  /** Null for a model without a known price. */
  cost: Cost | null
  /** Most that this conversation may spend. */
  cost_limit: Cost | null
  /** What fills the context, largest first. */
  items: ContextItem[]
}

/** An amount in one currency. */
export interface Cost {
  amount: number
  currency: string
  /** Whether Rawbyte calculated it from a price list instead of getting it from the provider. */
  is_estimate: boolean
}

/** One thing that the model can see. */
export interface ContextItem {
  id: string
  kind:
    "instructions" | "conversation" | "request" | "finding" | "file" | "fact"
  label: Untrusted<string>
  tokens: number
  /** Whether a person may take it out. */
  can_remove: boolean
}

/** Everything about a conversation except its messages. */
export interface ConversationState {
  title: Untrusted<string>
  run: RunState
  obstacle: Obstacle | null
  model: ModelChoice | null
  usage: Usage | null
  queue: QueuedMessage[]
  permissions: Permissions
  /** Oldest first. */
  approvals: OpenApproval[]
  /** Oldest first. */
  questions: Question[]
  /** Ready-made ways to begin or go on. */
  suggestions: string[]
  /** What reviewers said about the findings of this run. Null while nobody reviews any. */
  reviews: FindingReview[] | null
  /** How much of the agreed work is tested. Null while nothing measures it. */
  coverage: RunCoverage | null
}

/** The votes about one finding. */
export interface FindingReview {
  finding: EvidenceLink
  votes: {
    /** Such as `Rawbyte verifier` or `You`. */
    reviewer: string
    verdict: "waiting" | "confirms" | "doubts" | "rejects"
    reason: Untrusted<string> | null
  }[]
}

/** How much of the agreed work is tested. */
export interface RunCoverage {
  tested: number
  total: number
  /** What is left, most important first. */
  gaps: { label: Untrusted<string>; reason: string }[]
}

/** One conversation. */
export interface Conversation {
  id: ConversationId
  state: ConversationState
  messages: Message[]
}

// -----------------------------------------------------------------------------
// Messages
// -----------------------------------------------------------------------------

/** One message. */
export interface Message {
  id: MessageId
  author: "person" | "agent"
  time: Time
  /** Model that wrote it, as its provider names it. */
  model: string | null
  state: MessageState
  attachments: Attachment[]
  parts: Part[]
  /** What this answer alone used. */
  usage: { input: number; output: number; cost: Cost | null } | null
}

/** How an answer ended. */
export type MessageState =
  | { kind: "complete" }
  | { kind: "streaming" }
  | { kind: "stopped" }
  | {
      kind: "failed"
      reason: string
      /** The provider's own words. */
      detail: Untrusted<string> | null
      can_retry: boolean
    }
  /** The model declined. */
  | { kind: "refused"; detail: Untrusted<string> }

/** One piece of a message. */
export type Part =
  | { kind: "text"; id: string; text: Untrusted<string>; sources: Source[] }
  | {
      kind: "reasoning"
      id: string
      /** Several steps when the provider sends summaries, otherwise one. */
      steps: { title: Untrusted<string> | null; text: Untrusted<string> }[]
      is_running: boolean
      duration_ms: number | null
    }
  | { kind: "plan"; id: string; plan: Plan }
  | { kind: "tasks"; id: string; title: Untrusted<string>; tasks: Task[] }
  | { kind: "tool"; id: string; call: ToolCall }
  | { kind: "specialist"; id: string; specialist: Specialist }
  | { kind: "draft"; id: string; draft: Draft }
  | { kind: "decision"; id: string; decision: Decision }
  | { kind: "checkpoint"; id: string; name: string }

/** Something that proves a statement. */
export interface Source {
  /** The name that the text uses, as in `[^1]`. */
  mark: string
  evidence: EvidenceLink
  /** The exact part that was used. */
  excerpt: Untrusted<string> | null
}

/** A place in the project that a link opens. */
export interface EvidenceLink {
  kind: "exchange" | "finding" | "file" | "fact" | "callback"
  id: string
  label: Untrusted<string>
}

/** What the agent intends to do. */
export interface Plan {
  /** Counted from one. An approval holds for one version only. */
  version: number
  goal: Untrusted<string>
  state: "draft" | "waiting" | "approved" | "declined" | "replaced"
  steps: PlanStep[]
  stop_when: Untrusted<string>[]
  /** Most that the whole plan may use, whatever its steps add up to. */
  budget: Budget
}

/** One step of a plan. */
export interface PlanStep {
  id: string
  text: Untrusted<string>
  state: StepState
  /** Why it is blocked or was changed. */
  note: Untrusted<string> | null
  /** Most requests that the step may send. */
  requests: number
  /** Where it may send them. The scope still decides about each request. */
  targets: Untrusted<string>[]
  /** Who wrote it as it is now. */
  origin: "agent" | "changed_by_person" | "added_by_person"
}

/** One step exactly as a person approved it. */
export interface ApprovedStep {
  /** Null for a step that the person added. */
  id: PlanStep["id"] | null
  text: string
  requests: number
  targets: string[]
}

/** What a person decided about a plan. */
export type PlanAnswer =
  /** The whole plan as it was on screen, in order. Steps that are missing were removed. */
  | { approve: true; steps: ApprovedStep[]; budget: Budget }
  | { approve: false; message: string | null }

/** The state of one step or task. */
export type StepState = "waiting" | "running" | "done" | "blocked" | "changed"

/** Most that an approved plan may use. */
export interface Budget {
  requests: number
  minutes: number
  cost: Cost | null
}

/** One piece of work. */
export interface Task {
  id: string
  text: Untrusted<string>
  state: StepState
}

/** A second agent with one narrow job. */
export interface Specialist {
  role: string
  goal: Untrusted<string>
  model: string
  state: StepState
  tools: string[]
  /** What this role may never do. */
  limits: string[]
  tool_calls: number
  duration_ms: number | null
}

/** Text that a person can take over. */
export interface Draft {
  kind: "request" | "finding" | "report" | "rule" | "flow"
  title: Untrusted<string>
  text: Untrusted<string>
  /** Language for colors, such as `http` or `markdown`. */
  language: string
  version: number
}

/** A confirmation or a question after its answer. */
export interface Decision {
  sentence: string
  answer: "allowed_once" | "allowed_kind" | "declined" | "answered" | "expired"
  detail: string | null
  time: Time
}

// -----------------------------------------------------------------------------
// Tools
// -----------------------------------------------------------------------------

/** One use of a tool. */
export interface ToolCall {
  /** Tool name, such as `traffic_search`. */
  tool: string
  /** What the call does, written by Rawbyte. */
  sentence: string
  /** Why the model wants it. */
  purpose: Untrusted<string> | null
  state: "preparing" | "waiting" | "running" | "done" | "failed" | "declined"
  input: Untrusted<string>
  output: ToolOutput[]
  error: {
    code: string
    reason: string
    /** What the caller can do instead, such as "Ask for it in smaller parts." */
    next: string | null
    was_sent: boolean
  } | null
  duration_ms: number | null
  /** The real requests, findings and files that it made or used. */
  links: EvidenceLink[]
}

/** A result, in the shape that shows it best. */
export type ToolOutput =
  | {
      kind: "text"
      text: Untrusted<string>
      language: string | null
      /** Whole size when the text is only its beginning. */
      size_bytes: number | null
    }
  | {
      kind: "exchanges"
      rows: {
        id: `exc_${string}`
        method: Untrusted<string>
        host: Untrusted<string>
        path: Untrusted<string>
        status: number | null
        duration_ms: number | null
      }[]
      total: number
    }
  | {
      kind: "terminal"
      command: Untrusted<string>
      text: Untrusted<string>
      exit_code: number | null
    }
  | {
      kind: "checks"
      checks: {
        name: string
        result: "passed" | "failed" | "skipped"
        duration_ms: number | null
        detail: Untrusted<string> | null
      }[]
    }
  | { kind: "stack_trace"; text: Untrusted<string> }
  | {
      kind: "files"
      files: { path: Untrusted<string>; lines: number | null }[]
    }
  | {
      kind: "endpoint"
      method: Untrusted<string>
      path: Untrusted<string>
      parameters: {
        name: Untrusted<string>
        place: "path" | "query" | "header" | "cookie" | "body"
        type: Untrusted<string>
        is_required: boolean
      }[]
    }

// -----------------------------------------------------------------------------
// Attachments and what leaves the computer
// -----------------------------------------------------------------------------

/** Something that goes with a message. */
export interface Attachment {
  /** A `file` belongs to the project. A `disk_file` was chosen from this computer. */
  kind: "exchange" | "finding" | "file" | "disk_file"
  id: string
  label: Untrusted<string>
  /** Tokens that it takes, when known. */
  tokens: number | null
  /** Only this part of an exchange. Without it, everything goes along. */
  part?: ExchangePart
}

/** One message of an exchange, or some of its bytes. */
export interface ExchangePart {
  side: "request" | "response"
  /**
   * Bytes of the head followed by the body. Null means the whole message.
   *
   * SECURITY: secrets must be taken out of the whole message before it is cut, because half of a
   * secret no longer looks like one.
   */
  range: { offset: number; length: number; decoded: boolean } | null
}

/** A file that a person chose from this computer. The interface never learns its folder. */
export interface ChosenFile {
  id: string
  name: Untrusted<string>
  size_bytes: number
  /** What the content is, such as `PNG image`, whatever the name says. */
  type: string
  /** Whether the ending of the name promises something else. */
  has_misleading_name: boolean
  tokens: number | null
  /** Why it cannot go along. */
  problem: string | null
}

/** A message that is not sent yet. */
export interface MessageDraft {
  text: string
  attachments: Attachment[]
}

/** Exactly what a model would receive. */
export interface OutgoingPreview {
  /** Where it goes, such as `api.anthropic.com`. */
  destination: string
  /** Whether it stays on this computer. */
  is_local: boolean
  sections: {
    title: string
    text: Untrusted<string>
    /** Values that were taken out, by type and number. */
    removed: { kind: string; count: number }[]
  }[]
  tokens: number
}

// -----------------------------------------------------------------------------
// Models
// -----------------------------------------------------------------------------

/** Where a model runs, and with it who can read what is sent. */
export type ModelPlace = "this_computer" | "api_key" | "compatible" | "own_tool"

/** One way to reach models. */
export interface Provider {
  id: string
  /** Such as `Ollama` or `Anthropic`. */
  name: string
  place: ModelPlace
  /** Host or program that receives the data. */
  address: string
  /** Whether it is the suggested way to reach these models. */
  is_suggested: boolean
  /** Which installation of the person runs the models. Null for every other place. */
  own_tool: "claude_code" | "codex" | null
  state:
    | { kind: "ready" }
    | { kind: "checking" }
    | { kind: "needs_key" }
    /** An own installation without a sign-in. The person signs in there and never here. */
    | { kind: "signed_out"; command: string }
    | { kind: "not_found" }
    | { kind: "too_old"; found: string; needed: string }
    | { kind: "plan_limit"; resets: Time | null }
    /** What is wrong, and what to do next. */
    | { kind: "unavailable"; reason: string }
  models: Model[]
}

/** One model with what it can do. Null always means that nobody said, never "no". */
export interface Model {
  /** The provider's own identifier. */
  id: string
  name: Untrusted<string>
  context_size: number | null
  /** Effort levels in the provider's words, weakest first. Empty when it has none. */
  efforts: string[]
  default_effort: string | null
  /** Whether thinking can be switched, always runs, or does not exist. */
  thinking: "switchable" | "always" | "none" | null
  can_see_images: boolean | null
  can_use_tools: boolean | null
  /** For one million tokens. */
  price: { input: number; output: number; currency: string } | null
  /** Such as `8B, Q4_K_M`. */
  build: string | null
  /** Whether a local model is in memory. */
  is_loaded: boolean | null
  /** When the provider will switch it off. */
  retires: Time | null
}

/** The model of a conversation with its options. */
export interface ModelChoice {
  provider: string
  model: string
  effort: string | null
  thinking: boolean | null
}

/** Every provider, and whether data may leave the computer. */
export interface ModelList {
  providers: Provider[]
  /** Enforced by the engine at the network. */
  is_local_only: boolean
}

// -----------------------------------------------------------------------------
// Permissions and questions
// -----------------------------------------------------------------------------

/** What the agent may do in this project. */
export interface Permissions {
  mode: AgentMode
  /** Kinds of action that a person allowed. */
  rules: PermissionRule[]
}

/** Something that the agent wants to know. It never allows anything. */
export interface Question {
  id: string
  requester: { name: string; is_outside: boolean }
  text: Untrusted<string>
  choices: {
    id: string
    label: Untrusted<string>
    detail: Untrusted<string> | null
  }[]
  /** What an answer does not do, in fixed words of the engine. */
  notice: string
  takes_several: boolean
  takes_text: boolean
  asked: Time
}

/** Something that waits for a person, in any conversation or in none. */
export interface WaitingItem {
  /** Null when a script or an outside tool asks by itself. */
  conversation: { id: ConversationId; title: Untrusted<string> } | null
  asks:
    | { kind: "approval"; value: OpenApproval }
    | { kind: "question"; value: Question }
}

/** A person's answer to a question. */
export type QuestionAnswer =
  { kind: "answer"; choices: string[]; text: string | null } | { kind: "skip" }

// -----------------------------------------------------------------------------
// The source
// -----------------------------------------------------------------------------

/** What changed in an open conversation. */
export type ConversationEvent =
  /** Everything. Comes first, and again after a lost connection. */
  | { kind: "snapshot"; conversation: Conversation }
  | { kind: "state"; state: ConversationState }
  /** A new message, or a new version of a known one. */
  | { kind: "message"; message: Message }
  /** A new part, or a new version of a known one. */
  | { kind: "part"; message: MessageId; part: Part }
  /** More text at the end of a text part, or of the last step of a reasoning part. */
  | { kind: "text"; message: MessageId; part: string; more: string }
  /** Messages from this one on are gone, because an earlier one was edited or tried again. */
  | { kind: "cut"; from: MessageId }
  /** Nothing more will come, for example because somebody deleted the conversation. */
  | { kind: "closed"; reason: string }

/** Why a call failed, and what to do instead. */
export class ChatError extends Error {
  override readonly name = "ChatError"
  readonly next: string | null

  constructor(reason: string, next: string | null = null) {
    super(reason)
    this.next = next
  }
}

/**
 * Delivers conversations and carries out what a person decides.
 *
 * Every call rejects with an `Error` whose message can be shown, or with a {@link ChatError} when
 * there is a next step. Results arrive as events, so a call
 * settles when the engine has accepted it, not when the work is finished.
 */
export interface ChatSource {
  /** Returns conversations, newest first. `text` also searches in messages. */
  conversations(request: {
    text: string
    cursor: string | null
  }): Promise<{ conversations: ConversationSummary[]; next: string | null }>
  /** Reports that the history has to be read again. Returns a function that ends it. */
  watchConversations(changed: () => void): () => void
  /** Begins a conversation. The history leaves it out until it has a message. */
  create(mode: AgentMode): Promise<ConversationId>
  rename(id: ConversationId, title: string): Promise<void>
  remove(id: ConversationId): Promise<void>
  /** Copies a conversation up to a checkpoint. */
  branch(id: ConversationId, checkpoint: string): Promise<ConversationId>
  /** Starts with a snapshot. Returns a function that ends it. */
  watch(
    id: ConversationId,
    hear: (event: ConversationEvent) => void
  ): () => void
  /** Finds messages that contain a text, oldest first. */
  find(id: ConversationId, text: string): Promise<MessageId[]>

  /** Sends a message, or queues it while an answer is being written. */
  send(id: ConversationId, draft: MessageDraft): Promise<void>
  /** Replaces a message and everything after it. */
  edit(id: ConversationId, message: MessageId, text: string): Promise<void>
  /** Writes an answer again. */
  retry(id: ConversationId, message: MessageId): Promise<void>
  stop(id: ConversationId): Promise<void>
  /** Puts the queue into a new order. An entry that is left out is removed. */
  setQueue(id: ConversationId, entries: string[]): Promise<void>

  /** Rejects when `version` is no longer the newest one. */
  answerPlan(
    id: ConversationId,
    version: number,
    answer: PlanAnswer
  ): Promise<void>
  /** Reads and answers what waits in `approvals`. The result arrives as an event. */
  approvals: ApprovalSource
  /** Lists everything that waits for a person, oldest first. {@link watchConversations} tells when. */
  waiting(): Promise<WaitingItem[]>
  answerQuestion(id: string, answer: QuestionAnswer): Promise<void>

  /** Finds things in the project to attach. */
  attachable(
    kind: Exclude<Attachment["kind"], "disk_file">,
    text: string
  ): Promise<Attachment[]>
  /**
   * Lets the person choose files in the dialog of the system. Nothing is sent. Empty when they
   * chose none.
   */
  chooseFiles(): Promise<{ files: ChosenFile[]; largest_bytes: number }>
  /** Shows what a message would send, after redaction. Sends nothing. */
  preview(id: ConversationId, draft: MessageDraft): Promise<OutgoingPreview>
  removeContext(id: ConversationId, item: string): Promise<void>

  models(): Promise<ModelList>
  watchModels(changed: () => void): () => void
  chooseModel(id: ConversationId, choice: ModelChoice): Promise<void>
  setLocalOnly(isLocalOnly: boolean): Promise<void>
  setMode(id: ConversationId, mode: AgentMode): Promise<void>
  revokeRule(id: ConversationId, rule: string): Promise<void>

  /** Opens a request, finding or file in its own screen. */
  openEvidence(link: EvidenceLink): void
  /** Hands a draft to its own editor. */
  takeOver(draft: Draft): void
  /** Opens an address in the system browser. Call it only after the person agreed. */
  openAddress(address: string): Promise<void>
}
