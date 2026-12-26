/**
 * What the Traffic screen needs from the engine.
 *
 * The shapes are the engine's own wherever a command exists. The additions beside them name what a
 * table with a million rows needs on top. Everything inside `untrusted_content`, and every string of
 * {@link RowContext} and {@link ExchangeDetails}, was written by a target or by traffic: show it only
 * through `UntrustedText`.
 */
import type {
  EvidencePinInput,
  EvidencePinOutput,
  EvidenceUnpinInput,
  Part,
  PartInput,
  QueryCheckOutput,
  QueryCompleteOutput,
  Row,
  SideInput,
  TrafficAnnotateInput,
  TrafficAnnotateOutput,
  TrafficGetOutput,
  TrafficMessagesOutput,
} from "@rawbyte/protocol"

/** Identifies one exchange. */
export type ExchangeId = Row["id"]

/** Messages of a WebSocket, in order. */
export type StreamPage = Omit<TrafficMessagesOutput, "has_stream">

/** Names one version of the request or the response. */
export type { SideInput }

/** Names the request or the response as its author wrote it. */
export type MessageSide = Extract<SideInput, "request" | "response">

/** Identifies one recorded action, for undo. */
export type RecordedActionId = `act_${string}`

/** Largest page of a search, in rows. */
export const MAX_PAGE_ROWS = 500

/** Largest number of exchanges that one change of marks takes. */
export const MAX_MARKED_ROWS = 500

/** Largest piece of a body in one read, in bytes. */
export const MAX_PART_BYTES = 262_144

/** What the engine knows about an exchange beside its bytes. */
export interface RowContext {
  /** Place in the order of capture, counted from one. */
  number: number | null
  /** Who caused it, such as `browser`, `user` or `agent`. */
  source: string | null
  /** Identity that was used. */
  identity: string | null
  /** Whether the target was in scope. Null when nobody recorded it. */
  in_scope: boolean | null
}

/** One row of the table. */
export interface TrafficRow extends Row {
  context: RowContext
}

/** The query language's name of a field that can be sorted. */
export type SortField =
  | "time"
  | "method"
  | "host"
  | "path"
  | "status"
  | "response.type"
  | "response.size"
  | "duration"

/** An order that replaces the one in the query. */
export interface TrafficSort {
  field: SortField
  descending: boolean
}

/** Asks for one page of rows. */
export interface SearchRequest {
  /** Query text, exactly as typed. */
  query: string
  /** Null keeps the order of the query, or the newest first. */
  sort: TrafficSort | null
  /** Where an earlier page ended. Null starts at the beginning. */
  cursor: string | null
  /** Rows to pass over after the cursor. Only used with a source that reports a `total`. */
  skip: number
  /** Rows to return, at most {@link MAX_PAGE_ROWS}. */
  limit: number
}

/** One page of rows. */
export interface SearchPage {
  rows: TrafficRow[]
  /** Where the next page starts, or null at the end. */
  next_cursor: string | null
  /** Every matching exchange, or null when counting them would take too long. */
  total: number | null
  /** Whether later exchanges will enter at the start of this order. */
  newest_first: boolean
  /** Whether the search index still catches up. */
  indexing: boolean
  /** Exchanges that could not be checked because a body is damaged. */
  unreadable: ExchangeId[]
}

/** Names a header whose value fills a custom column. */
export interface HeaderColumn {
  side: SideInput
  /** Header name, compared without case. */
  name: string
}

/**
 * Looks for text in one message.
 *
 * The searched bytes are the head followed by the body, so offset 0 is the first byte that Raw shows.
 */
export interface FindRequest {
  id: ExchangeId
  side: SideInput
  /** Whether to undo compression and transfer coding of the body first. */
  decoded: boolean
  pattern: string
  is_regex: boolean
  match_case: boolean
  /** Matches to return at most. */
  limit: number
}

/** One place in a message, in bytes. */
export interface FindMatch {
  offset: number
  length: number
}

/** What a search in a message found. */
export interface FindResult {
  matches: FindMatch[]
  /** Whether there are more matches than the limit. */
  more: boolean
}

/** Milliseconds from the start of the exchange to each event. Null when it did not happen or is not recorded. */
export interface ExchangeTimings {
  /** Whether an open connection was used again. Null when that is not recorded. */
  reused: boolean | null
  /** The connection was open. */
  connected: number | null
  secured: number | null
  first_sent: number | null
  last_sent: number | null
  first_received: number | null
  finished: number | null
}

/** The protected connection. Null means that a value is not recorded, never that it is absent. */
export interface TlsDetails {
  version: string | null
  cipher: string | null
  key_exchange: string | null
  /** Protocol that the server agreed to, such as `h2`. */
  protocol: string | null
  /** Whether the handshake carried the server name. */
  sent_name: boolean | null
  /** Name that the certificate was issued to. */
  subject: string | null
  issuer: string | null
  valid_until: number | null
  /** Every problem found with the certificate. Empty when it is valid. */
  problems: string[] | null
}

/** One step of a chain of redirects. */
export interface RedirectStep {
  /** Null when the exchange was not stored. */
  id: ExchangeId | null
  status: number | null
  url: string
}

/** Where an exchange came from and how it was carried. */
export interface ExchangeDetails {
  protocol: string | null
  /** Address of the target. */
  ip: string | null
  timings: ExchangeTimings | null
  /** Whether TLS protected the connection. Null when that is not recorded. */
  is_encrypted: boolean | null
  tls: TlsDetails | null
  /** The whole chain in order, with this exchange in it. Empty without redirects. */
  redirects: RedirectStep[]
  /** How it ended, such as `complete` or `dropped`. Null while it runs. */
  outcome: string | null
  /** Why it did not complete. */
  failure: string | null
  /** Status codes before the final one, such as 103. */
  interim: number[]
  /** Fields after the body of the response. */
  trailers: { name: string; value: string }[]
  /** Why its content was not read. Null when it was in scope. */
  outside: string | null
  initiator: {
    /** Program that sent the request. */
    process: string | null
    device: string | null
    /** Page or exchange that led to the request. */
    referrer: string | null
  }
}

/** A finished change, with the name that undoes it. */
export type Recorded<Output> = Output & { action: RecordedActionId }

/**
 * The traffic of the open project.
 *
 * Every method rejects with an `Error` whose message can be shown, and stops early when its signal is
 * aborted.
 */
export interface TrafficSource {
  search: (request: SearchRequest, signal: AbortSignal) => Promise<SearchPage>
  /** Reads one exchange without its bodies. */
  get: (id: ExchangeId, signal: AbortSignal) => Promise<TrafficGetOutput>
  /** Reads part of a body, at most {@link MAX_PART_BYTES}. */
  read: (
    id: ExchangeId,
    part: Required<PartInput>,
    signal: AbortSignal
  ) => Promise<Part>
  details: (id: ExchangeId, signal: AbortSignal) => Promise<ExchangeDetails>
  /** Reads the messages of a WebSocket after a position. */
  messages: (
    id: ExchangeId,
    after: number,
    signal: AbortSignal
  ) => Promise<StreamPage>
  /** Reads header values for custom columns: one list per exchange, one entry per column. */
  headers: (
    ids: readonly ExchangeId[],
    columns: readonly HeaderColumn[],
    signal: AbortSignal
  ) => Promise<(string | null)[][]>
  /** SECURITY: The pattern must run in time that grows only with the size of the message. */
  find: (request: FindRequest, signal: AbortSignal) => Promise<FindResult>
  annotate: (
    input: TrafficAnnotateInput
  ) => Promise<Recorded<TrafficAnnotateOutput>>
  pin: (input: EvidencePinInput) => Promise<Recorded<EvidencePinOutput>>
  unpin: (input: EvidenceUnpinInput) => Promise<Recorded<EvidencePinOutput>>
  undo: (action: RecordedActionId) => Promise<void>
  redo: (action: RecordedActionId) => Promise<void>
  /** Checks a query. Its messages are shown as they are. */
  check: (text: string, signal: AbortSignal) => Promise<QueryCheckOutput>
  /** Suggests how to continue a query. The cursor counts UTF-16 units. */
  complete: (
    text: string,
    cursor: number,
    signal: AbortSignal
  ) => Promise<QueryCompleteOutput>
  /**
   * Hears that something in the traffic changed. It carries no rows, because the screen reads again
   * what it shows.
   *
   * @returns A function that ends it.
   */
  watch: (hear: () => void) => () => void
}
