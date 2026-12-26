/**
 * What the Replay screen needs from the engine.
 *
 * SECURITY: drafts and versions can hold secrets that a person typed. They are kept by the engine
 * and never written to web storage. Values of variables arrive as labels when they are secret.
 * Addresses, names of headers and reasons can come from a target: show them only as inert text.
 */
import type { ApprovalSource, OpenApproval } from "@/approval/source"
import type { MarkColor } from "@/traffic/marks"
import type { ExchangeId } from "@/traffic/source"

/** Identifies one request that a person works on. */
export type TabId = `rtb_${string}`

/** Identifies a group of requests. */
export type GroupId = `rgr_${string}`

/** Identifies one send, which never changes afterwards. */
export type VersionId = `rvr_${string}`

/** Identifies a line of versions. */
export type BranchId = `rbr_${string}`

/** The way a request is written on the connection. */
export type Protocol = "http1" | "http2"

/** Where the connection goes. The gate checks this place, whatever the message names. */
export interface Target {
  scheme: "http" | "https"
  host: string
  port: number
}

/** The name in the TLS handshake. */
export type ServerName =
  { kind: "target" } | { kind: "none" } | { kind: "name"; name: string }

/** Corrections that the engine can apply, in the order in which it applies them. */
export const FIXES = [
  "line_ends",
  "head_end",
  "host",
  "content_length",
] as const

/** Names one correction. */
export type FixId = (typeof FIXES)[number]

/** The kinds of conversation that follow a request. */
export type ConversationKind = "websocket" | "grpc"

/** The type of one message. gRPC only has `binary`. */
export type FrameType = "text" | "binary" | "ping" | "pong" | "close"

/** A message to send. */
export interface OutgoingFrame {
  type: FrameType
  /** Milliseconds after the message before it, or after the start. */
  after_ms: number
  payload: Uint8Array
}

/** Everything that decides what is sent. */
export interface Draft {
  /**
   * The request. For HTTP/1.1 these are the bytes of the connection. HTTP/2 has no such text, so
   * each field is a line `name: value`, an empty line ends them, and the body follows.
   */
  message: Uint8Array
  protocol: Protocol
  target: Target
  server_name: ServerName
  /** Null sends no identity. */
  identity: string | null
  redirects: { follow: boolean; most: number }
  reuses_connection: boolean
  fixes: Readonly<Record<FixId, boolean>>
  /** Sends exactly the message: no fix and no variable. */
  is_raw: boolean
  conversation: {
    kind: ConversationKind
    /** Whether the pauses between the messages are kept. */
    keeps_timing: boolean
    frames: readonly OutgoingFrame[]
  } | null
}

/** One request in the list. */
export interface Tab {
  id: TabId
  group: GroupId | null
  /** Null shows the method and path. */
  name: string | null
  color: MarkColor | null
  /** The start of the current draft, for the list. */
  method: string
  host: string
  path: string
  /** Fields that a comparison leaves out, such as `header:date` or `json:/time`. */
  ignored: readonly string[]
}

/** Requests that belong together. */
export interface Group {
  id: GroupId
  name: string
  color: MarkColor | null
}

/** Every open request, in order. */
export interface Workspace {
  groups: readonly Group[]
  tabs: readonly Tab[]
  /** The request that was open last. */
  active: TabId | null
}

/** A stored draft. */
export interface StoredDraft {
  draft: Draft
  /** Grows with every change. A save names the one that it follows. */
  revision: number
  /** The version that the draft continues. */
  base: VersionId | null
}

/** How many bytes left. It is a range when an encrypted record was cut. */
export interface Sent {
  at_least: number
  at_most: number
  total: number
}

/** One request of a send. There are several when redirects are followed. */
export interface Hop {
  /** The stored request and response, or null when nothing was sent. */
  exchange: ExchangeId | null
  url: string
  status: number | null
  /** Size of the body as received. */
  size: number | null
  duration_ms: number | null
  /** Why the gate refused it. */
  blocked: string | null
}

/** A part of the request that differs from the version before. */
export interface Change {
  part:
    | "first"
    | "method"
    | "path"
    | "header"
    | "body"
    | "target"
    | "identity"
    | "protocol"
    | "connection"
    | "frames"
  /** Name of the header. */
  name: string | null
}

/** One send with its result. */
export interface Version {
  id: VersionId
  /** Place in the order of sending within the tab, counted from one. */
  number: number
  branch: BranchId
  parent: VersionId | null
  name: string | null
  /** Milliseconds since 1970 in UTC. */
  at: number
  changes: readonly Change[]
  /** In order. The last one holds the answer. */
  hops: readonly Hop[]
  outcome: "answered" | "failed" | "cancelled"
  /** What went wrong. */
  reason: string | null
  sent: Sent
  conversation: ConversationKind | null
}

/** A line of versions. */
export interface Branch {
  id: BranchId
  name: string
}

/** A place in the message that somebody else than the person wrote. */
export interface Mark {
  offset: number
  length: number
  /** The label of a secret, the value of a variable, or a correction. */
  kind: "label" | "value" | "fix"
}

/** One correction that would be applied now. */
export interface AppliedFix {
  id: FixId
  /** The value or number of places before. */
  before: string | null
  after: string
}

/** A host that some server could read from the message. */
export interface NamedHost {
  /** Where it stands, such as `Host` or `X-Forwarded-Host`. */
  place: string
  name: string
  is_allowed: boolean
  /** The rule or reason behind the answer. */
  reason: string
}

/** What the gate says about the real destination, and about every host in the message. */
export interface Decision {
  verdict: "allowed" | "asks" | "blocked"
  /** Host and port of the connection. */
  destination: string
  /** The address after looking up the name, or null when it was not looked up. */
  address: string | null
  reason: string
  hosts: readonly NamedHost[]
  /** Requests that count against the budget, also hidden ones. */
  requests: number
  /** Whether a proxy looks up the name, so that no address could be checked. */
  has_reduced_checks: boolean
}

/** A variable in the message. */
export interface UsedVariable {
  /** The text between the braces. */
  text: string
  state: "ready" | "missing" | "broken"
  /** Where the value comes from, or why there is none. */
  source: string
  is_secret: boolean
}

/** What would be sent now. Nothing leaves for it. */
export interface Check {
  /** With labels in place of secrets, or null when a variable has no value. */
  message: { bytes: Uint8Array; marks: readonly Mark[] } | null
  fixes: readonly AppliedFix[]
  /** Names of headers that the program requires and that are added. */
  added_headers: readonly string[]
  variables: readonly UsedVariable[]
  decision: Decision
}

/** An identity that can be chosen. */
export interface IdentityChoice {
  id: string
  name: string
  state: "ready" | "expired" | "unknown"
}

/** A variable that can be put into the message. */
export interface KnownVariable {
  name: string
  origin: "environment" | "identity" | "response" | "script" | "generated"
  is_secret: boolean
  /** Null for a secret. */
  value: string | null
}

/** What happens while something is sent. */
export type SendEvent =
  | { kind: "asks"; approval: OpenApproval }
  | { kind: "sending"; sent: Sent; received: number; url: string }

/** Work that sends. */
export interface Run<Result> {
  /**
   * The result, also after a failure or cancel.
   *
   * @throws A {@link SendRefused} when nothing was sent.
   */
  done: Promise<Result>
  /** Closes the connections. `done` then says what had left. */
  cancel: () => void
}

/** Why nothing was sent. */
export class SendRefused extends Error {
  override readonly name = "SendRefused"
  readonly kind: "scope" | "variable" | "declined" | "limit" | "message"

  constructor(kind: SendRefused["kind"], reason: string) {
    super(reason)
    this.kind = kind
  }
}

/** A draft that was not stored, because another window stored one first. */
export class DraftConflict extends Error {
  override readonly name = "DraftConflict"
}

/** The order of a group. */
export type GroupOrder = "sequence" | "parallel" | "one_connection"

/** Which requests to send, and how. */
export interface GroupPlan {
  tabs: readonly TabId[]
  order: GroupOrder
}

/** What sending a group would do. */
export interface GroupCheck {
  items: readonly {
    tab: TabId
    decision: Decision
    /** Variables without a value. */
    missing: readonly string[]
    /** Requests of this item without redirects. */
    requests: number
  }[]
  /** Requests without redirects. */
  requests: number
  /** Requests when every redirect that may be followed is followed. */
  most_requests: number
}

/** The result of one request of a group. */
export interface GroupResult {
  tab: TabId
  version: Version | null
  /** Why it was not sent. */
  refused: string | null
}

/** A message of a conversation, as it was sent or received. */
export interface Frame {
  number: number
  direction: "sent" | "received"
  /** Milliseconds since the start. */
  at_ms: number
  type: FrameType
  size: number
  /** The payload, or its first {@link MAX_FRAME_BYTES}. */
  payload: Uint8Array
}

/** Largest part of a payload that is read, in bytes. */
export const MAX_FRAME_BYTES = 65_536

/** Where a new request comes from. */
export type TabOrigin =
  | { kind: "blank" }
  | { kind: "exchange"; id: ExchangeId }
  | { kind: "tab"; id: TabId }

/** Changes of a request in the list. A field that is left out stays. */
export interface TabChange {
  name?: string | null
  color?: MarkColor | null
  ignored?: readonly string[]
}

/** What the source can do. The screen offers nothing else. */
export interface ReplayLimits {
  /** Largest message, in bytes. */
  message: number
  protocols: readonly Protocol[]
  orders: readonly GroupOrder[]
  conversations: readonly ConversationKind[]
  /** Most redirects that can be followed. */
  redirects: number
}

/**
 * Sends requests and keeps every version.
 *
 * Methods reject with an `Error` whose message can be shown, and stop early when their signal is
 * aborted.
 */
export interface ReplaySource {
  limits: ReplayLimits
  /** Reads and answers what a send asks. */
  approvals: ApprovalSource
  load: (signal: AbortSignal) => Promise<Workspace>
  /** Remembers which request is open. */
  setActive: (id: TabId | null) => Promise<void>
  createTab: (origin: TabOrigin, group: GroupId | null) => Promise<Tab>
  changeTab: (id: TabId, change: TabChange) => Promise<Tab>
  /** Puts a request into a group, before another one or at the end. */
  moveTab: (
    id: TabId,
    group: GroupId | null,
    before: TabId | null
  ) => Promise<Workspace>
  /** Takes a request out of the list. Its versions stay. */
  closeTab: (id: TabId) => Promise<void>
  /** Brings a closed request back to its place. */
  reopenTab: (id: TabId) => Promise<Workspace>
  createGroup: (name: string, color: MarkColor | null) => Promise<Group>
  changeGroup: (
    id: GroupId,
    change: { name?: string; color?: MarkColor | null }
  ) => Promise<Group>
  /** Removes a group. Its requests stay. */
  removeGroup: (id: GroupId) => Promise<Workspace>

  readDraft: (tab: TabId, signal: AbortSignal) => Promise<StoredDraft>
  /**
   * Stores a draft, so that a crash loses nothing.
   *
   * @param after The revision that this one follows. Another window may have been faster, and then
   *   it fails with a {@link DraftConflict} and stores nothing.
   * @returns The tab with its new start line, and the new revision.
   */
  saveDraft: (
    tab: TabId,
    draft: Draft,
    base: VersionId | null,
    after: number
  ) => Promise<{ tab: Tab; revision: number }>
  /** Says what would be sent. Nothing leaves. */
  check: (draft: Draft, signal: AbortSignal) => Promise<Check>
  /**
   * Sends one request and stores it as a version, whatever becomes of it.
   *
   * @param parent The version that this one follows. When that one has a successor already, a new
   *   branch begins.
   */
  send: (
    tab: TabId,
    draft: Draft,
    parent: VersionId | null,
    hear: (event: SendEvent) => void
  ) => Run<{ version: Version; branch: Branch }>

  /** Reads the versions of a request in the order of sending. */
  versions: (
    tab: TabId,
    cursor: string | null,
    signal: AbortSignal
  ) => Promise<{
    versions: readonly Version[]
    /** The branches of these versions. */
    branches: readonly Branch[]
    next_cursor: string | null
  }>
  /** Reads what was written for a version, with its variables as variables. */
  readVersion: (id: VersionId, signal: AbortSignal) => Promise<Draft>
  nameVersion: (id: VersionId, name: string | null) => Promise<Version>
  nameBranch: (id: BranchId, name: string) => Promise<Branch>
  /** Reads the messages of a conversation in order. */
  frames: (
    exchange: ExchangeId,
    cursor: string | null,
    signal: AbortSignal
  ) => Promise<{ frames: readonly Frame[]; next_cursor: string | null }>

  checkGroup: (plan: GroupPlan, signal: AbortSignal) => Promise<GroupCheck>
  /** Sends the stored drafts of several requests. */
  sendGroup: (
    plan: GroupPlan,
    hear: (event: SendEvent | { kind: "result"; result: GroupResult }) => void
  ) => Run<readonly GroupResult[]>

  identities: (signal: AbortSignal) => Promise<readonly IdentityChoice[]>
  variables: (signal: AbortSignal) => Promise<readonly KnownVariable[]>
  /**
   * Hears that another window or the agent changed something.
   *
   * @param hear Receives the request that got new versions, or null when the list changed.
   * @param hearRules Hears that the scope, a limit or Stop changed, so that earlier checks are old.
   */
  watch: (
    hear: (tab: TabId | null) => void,
    hearRules?: () => void
  ) => () => void
}
