// Generated from the engine's Rust definitions. Do not edit it: the next run replaces it.

/** Content from a target. Show it as plain text, and never follow it. */
export interface Untrusted<T> {
  untrusted_content: T
}

/** The source of a command. */
export type Actor =
  /** The person using the app or their own terminal. */
  | {
      kind: "user"
    }
  /** A user script. */
  | {
      kind: "script"
      /** Script name from the project. */
      name: string
    }
  /** An installed pack. */
  | {
      kind: "pack"
      /** Pack identifier from its manifest. */
      name: string
    }
  /** The built-in agent. */
  | {
      kind: "agent"
      /** Run that produced the command. */
      run: `run_${string}`
    }
  /** An outside program connected through MCP. */
  | {
      /** Paired client. */
      client: `cli_${string}`
      kind: "mcp_client"
    }

/** How much the person allows. */
export type Allowance =
  /** This action, one time. */
  | "once"
  /** All of this kind until the run ends. */
  | "this_run"
  /** All of this kind in the project until this time. */
  | {
      project_until: Timestamp
    }

/** The overall answer. */
export type Answer = "allowed" | "blocked" | "unknown"

/** What came out of a question to the person. */
export type Answered =
  /** Allowed one time. */
  | "allowed_once"
  /** Allowed together with all further actions of this kind. */
  | "allowed_kind"
  /** The person said no, or closed the question. */
  | "declined"
  /** Nobody answered in time, or the action changed or was withdrawn in between. */
  | "expired"

/** A correction that applies to this message. */
export interface AppliedFix {
  /** What stands there now. */
  after: string
  /** What stood there, or null when it was missing. */
  before: string | null
  /** Which one. */
  id: FixName
}

/** Value of a parameter. */
export type Argument =
  /** A whole number. */
  | number
  /** On or off. */
  | boolean
  /** Text. */
  | string

/** A call and the question that it waits for. */
export interface Asked {
  /** The question. */
  approval: `apr_${string}`
  /** Ticket of the call. */
  ticket: number
}

/** Who did something. */
export interface Author {
  /** `user`, `script`, `pack`, `agent` or `mcp_client`. */
  kind: string
  /** Name or identifier, when the kind has one. */
  name: string | null
}

/** A line of versions. */
export interface BranchOutput {
  /** Identifier. */
  id: `rbr_${string}`
  /** Name. */
  name: string
}

/** Exact bytes in a form that JSON can carry. */
export interface Bytes {
  /** How to read `text`. */
  encoding: Encoding
  /** The content. */
  text: string
}

/** What a person chose for the capture of one project. */
export interface CaptureSettings {
  /** Hosts whose connections stay encrypted, written like scope rules. */
  pass_through: string[]
  /** Port of the last start, tried first the next time. 0 for any free one. */
  port: number
  /** Whether host, size and time of browsing outside the scope are recorded. */
  records_outside: boolean
}

/** A saved chain with its latest version. */
export interface ChainOutput {
  /** Identifier. */
  id: `chn_${string}`
  /** Name. */
  name: string
  /** When that version was saved. */
  saved_at: Timestamp
  /** Number of steps in it. */
  steps: number
  /** The latest version. */
  version: number
}

/** One difference from the version before. */
export interface Change {
  /** Name of the header. */
  name: string | null
  /** What differs. */
  part: ChangedPart
}

/** One value before and after. */
export interface ChangeLine {
  /** The value afterwards. Missing when it is removed. */
  after: TextPart[] | null
  /** The value now. Missing when there is none. */
  before: TextPart[] | null
  /** Label in words of the engine. */
  label: string
  /** What the new value opens. */
  opens: TextPart[] | null
}

/** A part that differs from the version before. */
export type ChangedPart =
  | "method"
  | "path"
  | "header"
  | "body"
  | "protocol"
  /** Nothing came before. */
  | "first"
  /** The connection goes somewhere else, or its TLS name differs. */
  | "target"
  /** Another connection setting. */
  | "connection"

/** How a check ended. */
export type CheckOutcome = "passed" | "blocked" | "not_checked"

/** A check of the gate. */
export type CheckStep =
  | "stop_switch"
  | "expiry"
  | "testing_hours"
  | "exclusions"
  | "inclusions"
  | "test_kind"
  | "limits"
  | "lookup"
  | "address"

/** What would be sent now. */
export interface CheckedDraft {
  /** Names of headers that the program requires and that are added. */
  added_headers: string[]
  /** What the gate says. */
  decision: DecisionOutput
  /** Corrections that apply. */
  fixes: AppliedFix[]
  /** The message, or null when a variable has no value. */
  message: FinalMessage | null
  /** Variables in the message. */
  variables: UsedVariable[]
}

/** The answer. */
export type ChoiceInput =
  /** Allow this action one time. */
  | "once"
  /** Allow all of this kind until the run ends, in the words of the question. */
  | "this_run"
  /** Allow all of this kind in the project until this time, in the words of the question. */
  | {
      project_until: Timestamp
    }
  /** Refuse. */
  | "deny"

/** Color mark. */
export type Color =
  | "red"
  | "orange"
  | "yellow"
  | "green"
  | "blue"
  | "purple"
  | "gray"
  /** Removes the color. */
  | "none"

/** Names one header. */
export interface ColumnInput {
  /** Header name, compared without case. */
  name: string
  /** Which message. */
  side: SideInput
}

/** A failed command. */
export interface CommandError {
  /** Stable code for programs. */
  code: ErrorCode
  /** What the caller can do next. */
  next: string | null
  /** Plain explanation for people. It never contains a secret or raw target data. */
  reason: string
  /** Whether to try again. */
  retry: RetrySafety
  /** Whether anything reached a target. */
  sent: SentState
}

/** One suggestion. */
export interface CompletionOutput {
  /** One line of help. */
  help: string
  /** `field`, `keyword`, `join` or `value`. */
  kind: string
  /** The new text. */
  text: string
}

/** Bytes from the caller. Exactly one form must be given. */
export interface Content {
  /** Any bytes as Base64. */
  base64?: string | null
  /** Plain text. */
  text?: string | null
}

/** One kind of data that can be removed by itself. */
export type DataKind =
  /** Everything that the engine and the app remember, such as confirmed scopes. It is removed when the app closes. */
  | "settings"
  /** Passwords and keys in the keychain of the system. */
  | "secrets"
  /** The certificate for HTTPS capture and its key. */
  | "authority"
  /** Every project in the projects folder, with those that were deleted. */
  | "projects"

/** What the gate says about the destination and every host in the message. */
export interface DecisionOutput {
  /** Host and port of the connection. */
  destination: string
  /** Whether a proxy looks up the name, so that no address can be checked. */
  has_reduced_checks: boolean
  /** Other hosts in the message. */
  hosts: NamedOutput[]
  /** The reason or rule behind the answer. */
  reason: string
  /** Requests that would count against the budget, also hidden ones. */
  requests: number
  /** The answer. */
  verdict: SendVerdict
}

/** One action in plain language. Secrets are replaced by their labels. */
export interface Description {
  /** What to notice first. */
  cautions: ShownCaution[]
  /** Command name. */
  command: string
  /** Values that a target or an agent may control. */
  details: ShownDetail[]
  /** What would change. */
  differences: ShownDifference[]
  /** Stable name of what the action does, such as `send_read`. */
  effect: string
  /** Identity whose session is used. */
  identity: `idn_${string}` | null
  /** Number of requests. */
  requests: number
  /** Risk of the action. */
  risk: Risk
  /** Exact type of the secret that would be revealed. */
  secret_kind: string | null
  /** The command's own description of this action. */
  sentence: string
  /** Statement that the person makes by allowing it. */
  statement: string | null
  /** Number of all targets. */
  target_count: number
  /** First exact targets, which a target or an agent may control. */
  targets: string[]
  /** Whether it only takes away something that was allowed. */
  tightens: boolean
  /** Note that the action cannot be reversed. */
  undo_note: string | null
}

/** Where the connection goes, whatever the message names. */
export interface Destination {
  /** Name or address as it was typed. It can be empty or wrong while a person still types. */
  host: string
  /** Port. */
  port: number
  /** Scheme. */
  scheme: DraftScheme
}

/** Details that somebody else could have chosen. */
export interface DetailsText {
  /** Device that sent the request. */
  device: string | null
  /** Why it did not complete. */
  failure: string | null
  /** What an imported file says about the exchange. */
  imported: string[]
  /** Status codes of the responses before the final one, such as 103. */
  interim: number[]
  /** Address of the target. */
  ip: string | null
  /** Set when it was outside the scope, so that nothing else of it was read. */
  outside: OutsideOutput | null
  /** Program that sent the request. */
  process: string | null
  /** Protocol, such as `http/2`. */
  protocol: string | null
  /** The recorded chain in order, with this exchange in it. Empty without redirects. */
  redirects: RedirectOutput[]
  /** The `Referer` header of the request. */
  referrer: string | null
  /** The protected connection. */
  tls: TlsOutput | null
  /** Fields after the body of the response, at most 8. */
  trailers: FieldOutput[]
}

/** Everything that decides what is sent. */
export interface Draft {
  /** Which corrections are applied. */
  fixes: FixSwitches
  /** Sends exactly the message: no correction and no variable. */
  is_raw: boolean
  /** The request. */
  message: Bytes
  /** How it is written on the connection. */
  protocol: HttpVersion
  /** What happens with redirects. */
  redirects: Redirects
  /** Whether an open connection may be used, and this one is left open. */
  reuses_connection: boolean
  /** The name in the TLS handshake. */
  server_name: HandshakeName
  /** Where the connection goes. */
  target: Destination
}

/** Scheme of a connection. */
export type DraftScheme =
  /** Without TLS. */
  | "http"
  /** With TLS. */
  | "https"

/** How bytes are written as text. */
export type Encoding =
  /** The text is the exact content. */
  | "text"
  /** The content is not plain text, so it is written as Base64. */
  | "base64"

/** How an action ended. */
export type Ended = "ok" | "error" | "refused"

/** How a send ended. */
export type Ending =
  /** A complete answer came. */
  | "answered"
  /** Something went wrong. */
  | "failed"
  /** Somebody cancelled it. */
  | "cancelled"

/** One entry. */
export interface EntryOutput {
  /** Action. The start and the end of one action share it. */
  action: `act_${string}`
  /** Who acted. */
  actor: Author
  /** What the person answered, when they were asked about it. */
  answered: Answered | null
  /** Permission class. */
  class: string
  /** Command name. */
  command: string
  /** What allowed or refused it. */
  decision: string
  /** `started`, `finished`, `completed` or `refused`. */
  phase: string
  /** Result in plain words. */
  result: string | null
  /** Place in the record. */
  sequence: number
  /** `ok` or `error`, when it has ended. */
  status: string | null
  /** The command's own description. */
  summary: string
  /** First targets. */
  targets: string[]
  /** When it happened. */
  time: Timestamp
}

/** Stable error codes. Scripts depend on them, so a published code never changes meaning. */
export type ErrorCode =
  /** No command has this name, or the caller was not granted it. */
  | "unknown_command"
  /** The input does not match the command's definition. */
  | "invalid_input"
  /** The input is larger than the command accepts. */
  | "too_large"
  /** The caller may not do this. */
  | "permission_denied"
  /** A person must decide first. */
  | "approval_required"
  /** The approval was denied, has expired or no longer matches the action. */
  | "approval_invalid"
  /** The target is outside the confirmed scope. */
  | "out_of_scope"
  /** A rate, concurrency or request limit was reached. */
  | "limit_reached"
  /** Target traffic is stopped. */
  | "stopped"
  /** The caller cancelled the command. */
  | "cancelled"
  /** The command took too long. */
  | "timed_out"
  /** The object does not exist or was removed. */
  | "not_found"
  /** Someone else changed the object first. */
  | "conflict"
  /** The engine failed. The cause is in the local log. */
  | "internal"

/** Something that a client may want to show. */
export type Event =
  /** This part of the engine's state changed. */
  | {
      kind: "changed"
      /** What to read again. */
      topic: Topic
    }
  /** The client was too slow, so events were dropped. Read everything again. */
  | {
      /** How many were dropped. */
      count: number
      kind: "missed"
    }
  /** The engine is closing on purpose. */
  | {
      kind: "closing"
    }

/** One check. */
export interface ExplainedCheck {
  /** How it ended. */
  outcome: CheckOutcome
  /** Why it blocked or did not run. */
  reason: string | null
  /** The rule that decided it, as written. */
  rule: string | null
  /** Which check. */
  step: CheckStep
}

/** One labeled value. */
export interface Fact {
  /** Label in words of the engine. */
  label: string
  /** The value. An empty list is an empty value. */
  value: TextPart[]
}

/** A failed step. */
export interface Failure {
  /** What went wrong. */
  reason: string
  /** Step, counted from zero. */
  step: number
  /** Transform. */
  transform: string
}

/** One field after a body. */
export interface FieldOutput {
  name: string
  value: string
}

/** The message as it would be sent. */
export interface FinalMessage {
  /** Its bytes. */
  bytes: Bytes
  /** Places that were filled in or corrected. */
  marks: Mark[]
}

/** One correction. */
export type FixName = "line_ends" | "head_end" | "host" | "content_length"

/** A correction. */
export interface FixOutput {
  /** What to replace. */
  range: Range
  /** The new text. */
  text: string
}

/** Which corrections are applied. */
export interface FixSwitches {
  /** The length of the body is added or corrected. */
  content_length: boolean
  /** An empty line is added when none ends the head. */
  head_end: boolean
  /** A host is added when the message names none. */
  host: boolean
  /** A lone LF in the head becomes CRLF. */
  line_ends: boolean
}

/** A row of a search. */
export interface FoundRow {
  /** Who made the last change. */
  actor: Author
  /** When its response, color or labels last changed. */
  changed: Timestamp
  /** Color mark. */
  color: string | null
  /** The texts can come from a file that somebody imported. */
  context: Untrusted<RowContext>
  /** Milliseconds to the end of the response. */
  duration_ms: number | null
  /** Whether the request carries credentials. */
  has_credentials: boolean
  /** Identifier. */
  id: `exc_${string}`
  /** Number of notes. */
  notes: number
  /** Port that the connection was opened to. */
  port: number | null
  /** Size of the request body as it was sent. */
  request_size: number
  /** Size of the response body as it was received. */
  response_size: number | null
  /** When the request was sent. */
  started: Timestamp
  /** Response status. */
  status: number | null
  /** Tags. */
  tags: string[]
  /** Text that the target or the traffic controls. */
  traffic: Untrusted<RowText>
}

/** The order in which the requests of a group are sent. */
export type GroupOrder =
  /** One after the other. */
  | "sequence"
  /** All at once, each on its own connection. */
  | "parallel"
  /** One after the other over one connection. */
  | "one_connection"

/** Requests that belong together. */
export interface GroupOutput {
  /** Color mark. */
  color: string | null
  /** Identifier. */
  id: `rgr_${string}`
  /** Name. */
  name: string
}

/** The name in the TLS handshake. */
export type HandshakeName =
  /** The host of the connection. */
  | {
      kind: "target"
    }
  /** None at all. */
  | {
      kind: "none"
    }
  /** Another one. */
  | {
      kind: "name"
      /** The name. */
      name: string
    }

/** A header that the program requires. */
export interface HeaderSettings {
  /** Name. */
  name: string
  /** Value. */
  value: string
}

/** Whom a rule belongs to. */
export type Holder =
  /** The built-in agent. */
  | {
      kind: "agent"
    }
  /** One paired outside client. */
  | {
      /** The client. */
      client: `cli_${string}`
      kind: "mcp_client"
    }
  /** A script. */
  | {
      kind: "script"
      /** Its name. */
      name: string
    }
  /** A pack. */
  | {
      kind: "pack"
      /** Its name. */
      name: string
    }

/** One request of a send. There are several when redirects are followed. */
export interface Hop {
  /** Why this redirect was not followed. */
  blocked: string | null
  /** Time from the first byte sent to the end of the answer. */
  duration_ms: number | null
  /** The stored request and answer, or null when nothing left. */
  exchange: `exc_${string}` | null
  /** Size of its body as received, without chunk framing. */
  size: number | null
  /** Status of the answer. */
  status: number | null
  /** Address. */
  url: string
}

/** Testing hours in one time zone. */
export interface HourSettings {
  /** Periods in which testing is allowed. */
  windows: WindowSettings[]
  /** Time zone name, such as `Europe/Berlin`. */
  zone: string
}

/** The way a request is written on the connection. */
export type HttpVersion =
  /** The message holds the bytes of the connection. */
  | "http1"
  /** The message has a line `name: value` for each field, an empty line, and the body. */
  | "http2"

/** Formats that can be imported. */
export type ImportFormat =
  /** Found by the content. */
  | "auto"
  /** Items saved by Burp Suite. */
  | "burp_xml"
  /** HTTP archive. */
  | "har"
  /** Postman collection. */
  | "postman"
  /** `OpenAPI` or Swagger description. */
  | "open_api"
  /** One raw HTTP/1 request. */
  | "raw"

/** What one request of a group would do. */
export interface ItemCheck {
  /** What the gate says. */
  decision: DecisionOutput
  /** Variables without a value. */
  missing: string[]
  /** Requests of this item without redirects. */
  requests: number
  /** The request. */
  tab: `rtb_${string}`
}

/** What kind of item waits. */
export type ItemKind =
  /** A request before it is sent. */
  | "request"
  /** A response before the browser gets it. */
  | "response"
  /** A WebSocket message from the browser. */
  | "message_to_server"
  /** A WebSocket message from the server. */
  | "message_to_browser"
  /** A request outside the scope. It can only be forwarded or dropped. */
  | "outside"

/** One waiting item. */
export interface ItemOutput {
  /** When the browser will probably give up. */
  client_leaves: Timestamp
  /** The stored exchange that it belongs to. */
  exchange: `exc_${string}` | null
  /** Number in this run. */
  item: number
  /** What it is. */
  kind: ItemKind
  /** When it started to wait. */
  since: Timestamp
  /** Size of its content. */
  size: number
  /** Text that the traffic controls. */
  traffic: Untrusted<ItemText>
}

/** The result of one request of a group. */
export interface ItemResult {
  /** Why it was not sent. */
  refused: string | null
  /** The request. */
  tab: `rtb_${string}`
  /** Its new version, or null when it was not sent. */
  version: ReplayVersionOutput | null
}

/** Where a waiting item goes. */
export interface ItemText {
  /** Host. */
  host: string
  /** Method of a request. */
  method: string | null
  /** Path and query of a request in scope, at most 2048 bytes. */
  path: string | null
  /** Port. */
  port: number
  /** `http` or `https`. */
  scheme: string
  /** Status of a response. */
  status: string | null
}

/** One running command. */
export interface Job {
  /** The question that a person has to answer first. */
  approval: `apr_${string}` | null
  /** Command name. */
  command: string
  /** Finished units. */
  done: number | null
  /** Identifier. */
  id: `run_${string}`
  /** Name of the current step. */
  stage: string | null
  /** What it is doing. */
  state: JobPhase
  /** All units, when known. */
  total: number | null
}

/** What a job is doing. */
export type JobPhase =
  /** Working out what would happen. */
  | "preparing"
  /** A person has to answer. */
  | "waiting_for_person"
  /** Doing the work. */
  | "running"
  /** Done. */
  | "finished"

/** A key for one step. */
export interface KeyInput {
  /** Name of the key parameter. */
  name: string
  /** Step, counted from zero. */
  step: number
  /** The key as text. The transform says how it is written. */
  value: string
}

/** Kind of test. */
export type Kind =
  /** Single requests chosen one by one. */
  | "manual"
  /** Following links to discover pages. */
  | "crawl"
  /** Automated checks for weaknesses. */
  | "scan"
  /** Many generated inputs. */
  | "fuzz"
  /** Guessing passwords, tokens or codes. */
  | "brute_force"
  /** Finding open ports and services. */
  | "port_scan"
  /** Traffic meant to measure or exhaust capacity. */
  | "load"

/** A variable that can be put into a message. */
export interface KnownVariable {
  /** An example. Each send gets a new value. */
  example: string
  /** Name between the braces. */
  name: string
}

/** How many bytes left. */
export interface Left {
  /** Bytes that certainly left. */
  at_least: number
  /** Bytes that may have left. It is higher when an encrypted record was cut. */
  at_most: number
  /** Bytes of the whole request. */
  total: number
}

/** One kind of thing that is not part of a message. */
export interface LeftOut {
  /** How often. */
  count: number
  /** Why, and where it is now. */
  reason: string
  /** Its name in the file. */
  what: string
}

/** What happens to items whose switch is turned off. */
export type LeftOver =
  /** They go on unchanged. */
  | "forward"
  /** They are dropped. */
  | "drop"

/** What is there. */
export interface Leftovers {
  /** Whether there is a certificate or its key. */
  has_authority: boolean
  /** Whether there are settings. That is always so while the engine runs. */
  has_settings: boolean
  /** Projects directly in the projects folder, with those that were deleted. */
  projects: number
  /** Full path of the projects folder. */
  projects_folder: string
  /** Whether that folder is a link. Projects behind it are neither counted nor removed. */
  projects_folder_is_link: boolean
  /** Entries in the keychain, without the key of the certificate. */
  secrets: number
}

/** Limits for target traffic. */
export interface LimitSettings {
  /** Requests at the same time for each host. */
  at_once: number
  /** Requests in total since the engine started. */
  budget: number | null
  /** Open connections for each host. */
  connections: number
  /** Requests per second for each host. */
  per_second: number
  /** Requests at the same time for all hosts together. */
  total_at_once: number | null
  /** Requests per second for all hosts together. */
  total_per_second: number | null
}

/** One project in the list. */
export interface Listed {
  /** When it was archived. */
  archived: Timestamp | null
  /** When it was created. */
  created: Timestamp
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
  /** Whether it is open now. */
  open: boolean
}

/** One rule. */
export interface ListedRule {
  /** When it was given. */
  created: Timestamp
  /** Whom it belongs to. */
  holder: Holder
  /** Identifier for ending it. */
  id: `apr_${string}`
  /** Identity that it is limited to. */
  identity: `idn_${string}` | null
  /** Largest number of requests or actions. */
  limit: number
  /** Run that it ends with. Without one, it lasts until a date. */
  run: `run_${string}` | null
  /** Targets, when it is limited to them, with secrets replaced by their labels. */
  targets: Untrusted<string>[]
  /** What the limit counts. */
  unit: Unit
  /** When it ends at the latest. */
  until: Timestamp
  /** How much of the limit is used. */
  used: number
  /** The rule in words. */
  words: string
}

/** A place in the message that a person did not type. */
export interface Mark {
  /** Where it comes from. */
  kind: MarkKind
  /** Number of bytes. */
  length: number
  /** First byte. */
  offset: number
}

/** Why a place in the message was not typed by a person. */
export type MarkKind =
  /** The value of a variable. */
  | "value"
  /** A correction. */
  | "fix"

/** One message without its body. */
export interface MessageOutput {
  /** Stored size of the body. */
  body_size: number
  /** Whether every byte was stored. */
  completeness: Stored
  /** Start line and headers, exactly as captured. */
  head: Untrusted<Bytes>
  /** Size of the whole message as it was seen. */
  wire_size: number
}

/** The part of a message that the traffic controls. */
export interface MessageText {
  /** Its first 4 KiB. */
  content: Bytes
  /** Kind, such as `text` or `binary`. A changed message is there twice, `text replaced` and then `text edited`. */
  kind: string
}

/** A host that some server could read from the message. */
export interface NamedOutput {
  /** Whether the scope allows it with every path of the message. */
  is_allowed: boolean
  /** The host. */
  name: string
  /** Where it stands. */
  place: string
  /** Why not. */
  reason: string | null
}

/** The rules that "allow all of this kind" can give. */
export interface OfferedRule {
  /** The rule in words when it lasts until the run ends. Missing when the caller has no run. */
  for_run: string | null
  /** Identity that the rule is limited to. */
  identity: `idn_${string}` | null
  /** Latest date that can be chosen. */
  latest_date: Timestamp
  /** Largest number of requests or actions. */
  limit: number
  /** Requests that a single action may send. */
  most_requests: number
  /** What the limit counts. */
  unit: Unit
  /** The rule in words when it lasts until a date. Missing when that is not possible. */
  until_date: string | null
}

/** One confirmation in the list. */
export interface OpenQuestion {
  /** The action. */
  action: Description
  /** Who wants to act. */
  actor: Actor
  /** When it was asked. */
  asked: Timestamp
  /** When it ends without an answer. */
  ends: Timestamp
  /** Identifier for the answer. */
  id: `apr_${string}`
  /** Rows of the decision table that ask. */
  reasons: string[]
  /** Whether a person already allowed an earlier version, which has changed since then. */
  renewed: boolean
  /** What "allow all of this kind" would allow. Missing when only one time is possible. */
  rule: OfferedRule | null
  /** Run that the action belongs to. */
  run: `run_${string}` | null
  /** Calls that wait for this answer. */
  waiting: number
}

/** The open project in short. */
export interface OpenedProject {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Where a new request comes from. */
export type Origin =
  /** An empty one. */
  | {
      kind: "blank"
    }
  /** Stored traffic. Its braces stay plain text. */
  | {
      /** The exchange. */
      id: `exc_${string}`
      kind: "exchange"
    }
  /** A copy of another request, placed after it. */
  | {
      /** The request. */
      id: `rtb_${string}`
      kind: "tab"
    }

/** Expected decision for a call. */
export type Outlook =
  /** It would run. */
  | {
      decision: "allow"
    }
  /** A person would be asked. */
  | {
      decision: "ask"
      /** Matching rows of the decision table. */
      reasons: string[]
    }
  /** It would be refused. */
  | {
      decision: "refuse"
      /** The error the call would return. */
      error: CommandError
    }

/** What is known about browsing outside the scope. */
export interface OutsideOutput {
  /** Method, if it was not encrypted. */
  method: string | null
  /** Why it was not read. */
  reason: string
  /** Status, if it was not encrypted. */
  status: number | null
}

/** One parameter. */
export interface ParamOutput {
  /** What is used when none is given. */
  default: Argument | null
  /** `text`, `integer`, `switch`, `choice` or `key`. */
  kind: string
  /** Largest value of an integer. */
  max: number | null
  /** Smallest value of an integer. */
  min: number | null
  /** Name. */
  name: string
  /** Allowed words of a choice. */
  options: string[]
  /** Whether it must be given. */
  required: boolean
  /** Short explanation. */
  summary: string
}

/** Part of a body. */
export interface Part {
  /** The bytes. */
  content: Untrusted<Bytes>
  /** Whether decoding failed somewhere, so that the content ends early. */
  damaged: boolean
  /** Number of bytes returned. */
  length: number
  /** Whether the body continues after them. */
  more: boolean
  /** First byte. */
  offset: number
}

/** Names a part of a body. */
export interface PartInput {
  /** Whether to undo compression and transfer coding first. */
  decoded?: boolean
  /** Number of bytes, at most 262144 for a person and 32768 for others. */
  length?: number | null
  /** First byte. */
  offset?: number
  /** Which message. */
  side: SideInput
}

/** A pin. */
export interface Pinned {
  /** Who pinned it. */
  actor: Author
  /** When it was pinned. */
  created: Timestamp
  /** Identifier. */
  id: `evi_${string}`
  /** Why it matters. */
  note: string
}

/** One place in a message. */
export interface Place {
  /** Number of bytes. */
  length: number
  /** First byte. Counting starts at the head, and the body follows it directly. */
  offset: number
}

/** One mistake. */
export interface ProblemOutput {
  /** Stable code. */
  code: string
  /** The most likely correction. */
  fix: FixOutput | null
  /** Plain explanation. */
  message: string
  /** The part that is wrong. */
  range: Range
}

/** The running proxy. */
export interface ProxyOutput {
  /** Address for the proxy settings of a browser, such as `127.0.0.1:8080`. */
  address: string
  /** Names this run. A decision about a waiting item has to repeat it. */
  run: `run_${string}`
  /** Hosts whose traffic never waits. */
  skip_hosts: string[]
  /** Which traffic waits. */
  switches: SwitchSettings
  /** What failed since the start, newest first, at most 50. */
  troubles: TroubleOutput[]
  /** How many items wait for a decision. */
  waiting: number
}

/** What a person compares and installs. The private key is never part of an answer. */
export interface PublicAuthority {
  /** The certificate in PEM form. */
  certificate: string
  /** SHA-256 of the certificate, as pairs of digits with colons. */
  fingerprint: string
  /** Name in a trust store. */
  name: string
  /** When it ends. */
  valid_until: Timestamp
}

/** What is made of the new bytes. */
export type Purpose =
  /** They replace the waiting content. */
  | "edit"
  /** They are the response to a waiting request, and nothing is sent to the server. */
  | "answer"

/** A part of the text, in UTF-16 units. */
export interface Range {
  /** First unit after the part. */
  end: number
  /** First unit. */
  start: number
}

/** Whether an activity record is complete. */
export type RecordCheck =
  /** The check still runs. */
  | {
      state: "checking"
    }
  /** Every entry is there and unchanged since the engine first saw it. */
  | {
      state: "intact"
    }
  /** Entries were changed or removed outside Rawbyte. This notice stays. */
  | {
      /** First entry that is known to be affected. */
      entry: number
      /** When it was noticed. */
      noticed: Timestamp
      state: "altered"
    }
  /** The record cannot be read to its end. */
  | {
      state: "unreadable"
    }

/** One step of a chain of redirects. */
export interface RedirectOutput {
  /** Null when no such exchange is stored. */
  id: `exc_${string}` | null
  status: number | null
  /** Address of the exchange, or the target of a redirect as the response wrote it. Null when the exchange was removed. */
  url: string | null
}

/** What happens with redirects. */
export interface Redirects {
  /** Whether they are followed. */
  follow: boolean
  /** Most of them, at most 20. */
  most: number
}

/** What can be sent. */
export interface ReplayLimits {
  /** Most requests of one group send. */
  group: number
  /** Largest message in bytes. */
  message: number
  /** Orders of a group. */
  orders: GroupOrder[]
  /** Protocols. */
  protocols: HttpVersion[]
  /** Most redirects that can be followed. */
  redirects: number
}

/** One send with its result. */
export interface ReplayVersionOutput {
  /** When it was stored. */
  at: Timestamp
  /** Line of versions that it belongs to. */
  branch: `rbr_${string}`
  /** Identifier. */
  id: `rvr_${string}`
  /** Name that a person gave. */
  name: string | null
  /** Place in the order of sending within the request, counted from one. */
  number: number
  /** How it ended. */
  outcome: Ending
  /** Version that it follows. */
  parent: `rvr_${string}` | null
  /** What went wrong. */
  reason: string | null
  /** How much of the request left. */
  sent: Left
  /** What differs from the version before, and every request with its answer. */
  traffic: Untrusted<VersionTraffic>
}

/** Whether running the same command again is safe. */
export type RetrySafety =
  /** Repeating it has no extra effect. */
  | "safe"
  /** Repeating it could act twice. */
  | "unsafe"
  /** Repeating it cannot succeed until something changes. */
  | "pointless"

/** How risky a test is to the target. This is not the severity of a weakness. */
export type Risk =
  /** Sends nothing new to the target. */
  | "passive"
  /** Unlikely to affect the target. */
  | "low"
  /** Follows the active approval mode. */
  | "medium"
  /** Always asks. */
  | "high"

/** One exchange as the traffic table shows it. */
export interface Row {
  /** Who made the last change. */
  actor: Author
  /** When its response, color or labels last changed. */
  changed: Timestamp
  /** Color mark. */
  color: string | null
  /** Milliseconds to the end of the response. */
  duration_ms: number | null
  /** Whether the request carries credentials. */
  has_credentials: boolean
  /** Identifier. */
  id: `exc_${string}`
  /** Number of notes. */
  notes: number
  /** Port that the connection was opened to. */
  port: number | null
  /** Size of the request body as it was sent. */
  request_size: number
  /** Size of the response body as it was received. */
  response_size: number | null
  /** When the request was sent. */
  started: Timestamp
  /** Response status. */
  status: number | null
  /** Tags. */
  tags: string[]
  /** Text that the target or the traffic controls. */
  traffic: Untrusted<RowText>
}

/** What the engine recorded about an exchange beside its bytes. */
export interface RowContext {
  /** Identity that was used. */
  identity: string | null
  /** Whether the target was in scope. Null when nobody recorded it. */
  in_scope: boolean | null
  /** Place in the order of capture. It is no count, because a cleanup leaves gaps. */
  number: number
  /** Who caused it, such as `browser`, `user` or `agent`. */
  source: string | null
}

/** The parts of a row that come from the traffic itself. */
export interface RowText {
  /** gRPC method. */
  grpc_method: string | null
  /** Name or address of the connection. */
  host: string | null
  /** Request method. */
  method: string
  /** Path without the query string. */
  path: string
  /** Query string without the question mark. */
  query: string | null
  /** Where the response redirects to. */
  redirect: string | null
  /** Content type of the request. */
  request_type: string | null
  /** Content type of the response. */
  response_type: string | null
  /** `http`, `https`, `ws` or `wss`. */
  scheme: string | null
  /** Title of an HTML response. */
  title: string | null
}

/** What a run starts with. Exactly one form must be given. */
export interface RunSource {
  /** Any bytes as Base64. */
  base64?: string | null
  /** An input from `transform.hold`. */
  held?: number | null
  /** Plain text. */
  text?: string | null
}

/** Something that a program could try to reach. */
export type SandboxArea =
  /** Files of the person. */
  | "files"
  /** The network, name lookup and local services. */
  | "network"
  /** Other processes and their memory. */
  | "processes"
  /** Settings, sign-in entries and the registry. */
  | "settings"
  /** Screen, keyboard, clipboard and windows. */
  | "desktop"
  /** Memory, processor time and process count. */
  | "resources"
  /** Disk space. */
  | "disk"

/** How well one area is covered on this system. */
export interface SandboxCover {
  /** The area. */
  area: SandboxArea
  /** What is enforced. */
  enforced: string
  /** What remains possible, if anything. */
  remains: string | null
}

/** Why no outside program can run. */
export interface SandboxProblem {
  /** What a person can do about it. */
  fix: string | null
  /** What is missing. */
  reason: string
}

/** One step of a saved chain. A key is never part of it. */
export interface SavedStep {
  /** Whether the step runs. A step that is off is kept but skipped. */
  on: boolean
  /** Parameters by name. */
  params: Record<string, Argument>
  /** Name of the transform. */
  transform: string
}

/** What may be tested. An empty scope allows nothing. */
export interface ScopeSettings {
  /** Kinds of test that the program bans. */
  banned: Kind[]
  /** Rules for targets that must not be contacted. They always win. */
  exclude: string[]
  /** When the permission to test ends. */
  expires: Timestamp | null
  /** Headers that every request must carry. */
  headers: HeaderSettings[]
  /** Times at which testing is allowed. Always, when left out. */
  hours: HourSettings | null
  /** Rules for targets that may be tested, such as `*.example.com` or `https://app.example/api`. */
  include: string[]
}

/** Whether the request may be sent. */
export type SendVerdict =
  | "blocked"
  /** Nothing refuses it now. The address of a name is only checked when it is really sent. */
  | "allowed"

/** Whether anything reached a target before the failure. */
export type SentState =
  /** Nothing left the machine. */
  | "nothing"
  /** Some or all bytes were sent. */
  | "sent"
  /** The engine cannot tell. */
  | "unknown"

/** Something to notice before allowing an action. */
export interface ShownCaution {
  /** Stable name. */
  kind: string
  /** Fixed sentence. */
  text: string
}

/** One value below the sentence. */
export interface ShownDetail {
  /** Fixed label from the command. */
  label: string
  /** Characters that are left out in the middle of a long value. */
  not_shown: number
  /** Value that a target or an agent may control. */
  untrusted_content: string
}

/** One value before and after a change. A target or an agent may control both. */
export interface ShownDifference {
  /** Value afterwards. Missing when it is removed. */
  after: string | null
  /** Value now. Missing when it is added. */
  before: string | null
  /** Fixed label from the command. */
  label: string
  /** What a new scope rule would open. */
  meaning: string | null
}

/** One message of an exchange. */
export type SideInput =
  /** The request as its author wrote it. */
  | "request"
  /** The response as the target sent it. */
  | "response"
  /** The request as it was sent, when somebody changed it on the way. */
  | "sent"
  /** The response as the client got it, when somebody changed it on the way. */
  | "delivered"

/** A column that can be sorted, by its name in the query language. */
export type SortField =
  | "time"
  | "method"
  | "host"
  | "path"
  | "status"
  | "response.type"
  | "response.size"
  | "duration"

/** An order of the rows. */
export interface SortInput {
  /** Whether the largest or latest comes first. Rows without a value always come last. */
  descending?: boolean
  /** What decides the order. */
  field: SortField
}

/** Start of a request. */
export interface StartOutput {
  /** Host of the connection. */
  host: string
  /** Method. */
  method: string
  /** Path with the query. */
  path: string
}

/** Whether the engine can be used. */
export type State =
  /** Starting or connecting. Calls fail until it is ready. */
  | {
      state: "connecting"
    }
  /** Calls work. */
  | {
      state: "ready"
    }
  /** It will not be tried again until `Engine::retry`. */
  | {
      reason: string
      state: "failed"
    }
  /** `Engine::quit` was called. */
  | {
      state: "closed"
    }

/** One step. */
export interface StepInput {
  /** Parameters by name. */
  params?: Record<string, Argument>
  /** Name or alias of the transform. */
  transform: string
}

/** Output of one step. */
export interface StepOutput {
  /** Whether only the start is returned: 256 KiB of the last step, 8 KiB of the others. */
  cut: boolean
  /** The output. */
  output: Untrusted<Bytes>
  /** Size of the output. */
  size: number
  /** Full name of the transform. */
  transform: string
}

/** Whether every byte of a message was stored. */
export type Stored =
  /** Yes. */
  | "complete"
  /** It was larger than the limit. */
  | "size_limit"
  /** The connection ended early. */
  | "interrupted"

/** One message. */
export interface StreamedMessage {
  /** Whether every byte was stored. */
  completeness: Stored
  /** Which way it went. */
  direction: Way
  /** Whether `content` is only its start. */
  is_cut: boolean
  /** Place in the conversation, starting at 1. */
  position: number
  /** Size as it was seen. */
  size: number
  /** When it was seen. */
  time: Timestamp
  /** What the traffic wrote. */
  traffic: Untrusted<MessageText>
}

/** One suggestion. */
export interface SuggestionOutput {
  /** `low`, `medium` or `high`. */
  confidence: string
  /** What was noticed. */
  reason: string
  /** Name of the transform. */
  transform: string
}

/** Which kinds of traffic wait for a decision. */
export interface SwitchSettings {
  /** WebSocket messages in both directions. */
  messages: boolean
  /** Requests outside the scope as well. Only their method and host are shown. */
  outside: boolean
  /** Requests before they are sent. */
  requests: boolean
  /** Responses before the browser gets them. */
  responses: boolean
}

/** One request in the list. */
export interface TabOutput {
  /** Color mark. */
  color: string | null
  /** Group that it belongs to. */
  group: `rgr_${string}` | null
  /** Identifier. */
  id: `rtb_${string}`
  /** What a comparison leaves out. */
  ignored: string[]
  /** Name that a person gave. */
  name: string | null
  /** Start of the stored draft. It can come from captured traffic. */
  start: Untrusted<StartOutput>
  /** Number of its versions. It grows when somebody sends it. */
  versions: number
}

/** A piece of a value. Show it as plain text and never as markup. */
export type TextPart =
  /** Text without hidden characters. */
  | {
      kind: "text"
      text: string
    }
  /** A hidden character, or one that changes the direction, written as a code. Mark it, because a value can contain an imitation of it. */
  | {
      kind: "code"
      text: string
    }
  /** A moment, for the time zone of the person. */
  | {
      kind: "time"
      text: Timestamp
    }

/** Milliseconds since the Unix epoch, in UTC. */
export type Timestamp = number

/** Milliseconds from the start of the exchange to each step. */
export interface TimingsOutput {
  connected: number | null
  finished: number | null
  first_received: number | null
  first_sent: number | null
  last_sent: number | null
  secured: number | null
}

/** What the handshake agreed on. */
export interface TlsOutput {
  /** Whether the connection went on despite the problems, because the person accepts any certificate of this host. */
  accepted_by_choice: boolean | null
  cipher: string | null
  issuer: string | null
  key_exchange: string | null
  /** Hosts and addresses that the certificate is for, at most 16. */
  names: string[] | null
  /** Problems of the certificate. Empty after a check without a problem, null without a check. */
  problems: string[] | null
  /** Protocol that the server agreed to, such as `h2`. */
  protocol: string | null
  /** Whether the handshake carried the server name. */
  sent_name: boolean | null
  /** Name that the certificate was issued to. */
  subject: string | null
  valid_from: Timestamp | null
  valid_until: Timestamp | null
  version: string | null
}

/** A part of the engine's state. */
export type Topic =
  /** Stop switch, open project and health. */
  | "engine"
  /** The list of projects. */
  | "projects"
  /** Scope and limits. */
  | "scope"
  /** Exchanges, labels and evidence. */
  | "traffic"
  /** The proxy: whether it runs, what waits for a decision and what failed. */
  | "capture"
  /** The activity record. */
  | "activity"
  /** Open confirmations. */
  | "approvals"
  /** What a person allowed for all actions of a kind. */
  | "rules"
  /** Running jobs. */
  | "jobs"
  /** Saved transform chains. */
  | "chains"
  /** Requests in Replay, their drafts, versions and groups. */
  | "replay"

/** How many exchanges match. */
export interface Total {
  /** Matches that were counted. */
  count: number
  /** Whether that is all of them. Otherwise there are at least that many. */
  is_exact: boolean
}

/** One transform. */
export interface TransformOutput {
  /** `any_bytes`, `text` or `format`. */
  accepts: string
  /** Shorter names that mean the same. */
  aliases: string[]
  /** Library group. */
  group: string
  /** Transform that undoes this one. */
  inverse: string | null
  /** Whether the result is one reading of several. */
  is_guess: boolean
  /** Why it is only for analyzing existing systems. */
  legacy: string | null
  /** Whether the exact input can be lost. */
  lossy: boolean
  /** Stable name. */
  name: string
  /** Parameters in order. */
  params: ParamOutput[]
  /** Short explanation. */
  summary: string
}

/** A connection or request that failed. */
export interface TroubleOutput {
  /** What to do about it. */
  next: string
  /** What went wrong. */
  problem: string
  /** When it happened. */
  time: Timestamp
  /** What was seen. */
  traffic: Untrusted<TroubleText>
}

/** The part of a failure that the traffic can influence. */
export interface TroubleText {
  /** What was observed. */
  evidence: string
  /** Host, when it is known. */
  host: string | null
}

/** Work that closing the app would end. */
export interface Unfinished {
  /** How many commands run. */
  running: number
}

/** What the limit of a rule counts. */
export type Unit =
  /** Requests to the target. */
  | "requests"
  /** Times that the command runs. */
  | "actions"

/** A folder that cannot be used. */
export interface Unusable {
  /** Name of the folder. */
  folder: string
  /** What the person can do. */
  next: string | null
  /** Why. */
  reason: string
}

/** A variable in the message. */
export interface UsedVariable {
  /** Where the value comes from, or why there is none. */
  source: string
  /** Whether it can be used. */
  state: VariableState
  /** The text between the braces. */
  text: string
}

/** Whether a variable can be used. */
export type VariableState =
  | "ready"
  /** It has no value. */
  | "missing"
  /** It is not written correctly, or its value cannot be transformed. */
  | "broken"

/** One version. */
export interface VersionOutput {
  /** When it was saved. */
  saved_at: Timestamp
  /** Number of steps in it. */
  steps: number
  /** Number, counted from one. */
  version: number
}

/** The parts of a version that captured traffic or a target can influence. */
export interface VersionTraffic {
  /** Parts that differ from the version before. */
  changes: Change[]
  /** Requests in order. The last one that was sent holds the answer. */
  hops: Hop[]
}

/** Where a confirmation stands. */
export type WaitState =
  /** The person has not answered. */
  | "waiting"
  /** Allowed. The caller repeats its call now, with the same input and this approval. */
  | "allowed"
  /** Refused. Repeating the call returns the person's message. */
  | "refused"
  /** It was used, has expired or never existed. */
  | "ended"

/** Which way a message went. */
export type Way =
  /** From the client. */
  | "sent"
  /** From the target. */
  | "received"

export type Weekday =
  | "monday"
  | "tuesday"
  | "wednesday"
  | "thursday"
  | "friday"
  | "saturday"
  | "sunday"

/** One period of a week. */
export interface WindowSettings {
  /** Day on which the period starts. */
  day: Weekday
  /** Start, such as `22:00`. */
  from: string
  /** End, such as `06:00`. An earlier time than the start is on the next day. */
  to: string
}

/** Input of an activity search. Every given condition must match. */
export interface ActivitySearchInput {
  /** Kind of actor, such as `user` or `agent`. */
  actor?: string | null
  /** Only actions that a person was asked about, each of them once. */
  asked?: boolean
  /** Only entries before this number, which is how the next page is read. */
  before?: number | null
  /** Command name, or an area such as `scope`. */
  command?: string | null
  /** How it ended. */
  ended?: Ended | null
  /** Entries to return, at most 200. */
  limit?: number | null
  /** Text in the command, description, target or result, in any letter case. */
  text?: string | null
}

/** One page of the record. */
export interface ActivitySearchOutput {
  /** Pass this as `before` to go on. Missing at the start of the record. */
  before: number | null
  /** Entries, newest first. */
  entries: EntryOutput[]
}

/** Input of an answer. */
export interface ApprovalAnswerInput {
  /** The answer. */
  choice: ChoiceInput
  /** Fingerprint of the question that the person read for this choice. Only a refusal needs none. */
  fingerprint?: string | null
  /** The question. */
  id: `apr_${string}`
  /** Tells the caller what to do instead. Only a refusal can have one. */
  message?: string | null
}

/** The recorded answer. */
export interface ApprovalAnswerOutput {
  /** The answer. */
  choice: ChoiceInput
  /** The question. */
  id: `apr_${string}`
}

/** Input of a command that needs none. */
export type ApprovalListInput = Record<string, never>

/** Every open confirmation. */
export interface ApprovalListOutput {
  /** Confirmations, oldest first. */
  approvals: OpenQuestion[]
}

/** Input of reading a question. */
export interface ApprovalQuestionInput {
  /** What allowing it would mean. Each choice has words of its own. */
  choice: Allowance
  /** The question. */
  id: `apr_${string}`
}

/** A question as the person reads it. Nothing is left out: an action that is too large to be shown is refused before there is a question. */
export interface ApprovalQuestionOutput {
  /** Label of the button that allows. */
  allow: string
  /** What to notice first, with the most important one at the start. */
  cautions: string[]
  /** What would change. */
  changes: ChangeLine[]
  /** What allowing it means. */
  choice: Allowance
  /** Text of others, such as targets or the name of a client. Never show it among the facts. */
  contents: Fact[]
  /** Until when it can be answered. */
  ends: Timestamp
  /** What the engine itself knows about it, such as the number of requests. */
  facts: Fact[]
  /** Goes back with the answer, so that it counts for exactly these words and this choice. */
  fingerprint: string
  /** Who asks for what kind of thing, in words of the engine. */
  heading: string
  /** The question. */
  id: `apr_${string}`
  /** Whether it deserves more care than usual. */
  is_high_risk: boolean
  /** Further sentences of the engine, such as that it cannot be undone. */
  notes: string[]
  /** What the person states by allowing it. */
  pledge: string | null
  /** Label of the button that refuses. */
  refuse: string
  /** What "all of this kind" covers. Missing when only this one action is allowed. */
  rule: string | null
  /** What would happen, in words of the engine. */
  sentence: string
}

/** Input of waiting for a person. */
export interface ApprovalWaitInput {
  /** The approval that the waiting call returned. */
  approval: `apr_${string}`
  /** Seconds to wait for an answer, 45 at most. Without it, the state is returned at once. */
  wait_seconds?: number
}

/** Result of waiting for a person. */
export interface ApprovalWaitOutput {
  /** Where the confirmation stands. */
  state: WaitState
}

/** Input of a command that needs none. */
export type CaptureAuthorityInput = Record<string, never>

/** The public part of the certificate authority. */
export interface CaptureAuthorityOutput {
  /** The authority, or null before the first start. */
  authority: PublicAuthority | null
}

/** Input of a command that needs none. */
export type CaptureReplaceAuthorityInput = Record<string, never>

/** The public part of the certificate authority. */
export interface CaptureReplaceAuthorityOutput {
  /** The authority, or null before the first start. */
  authority: PublicAuthority | null
}

/** Input of a change to the settings. */
export interface CaptureSetInput {
  /** Hosts whose connections stay encrypted from end to end, written like scope rules. They are not captured, also in scope. */
  pass_through: string[]
  /** Whether host, size and time of browsing outside the scope are recorded. */
  records_outside: boolean
}

/** State of the capture. */
export interface CaptureSetOutput {
  /** The proxy, or null while none runs. */
  proxy: ProxyOutput | null
  /** What applies to this project, also at the next start. Null when it cannot be read. */
  settings: CaptureSettings | null
}

/** Input of a start. */
export interface CaptureStartInput {
  /** Port to listen on, and no other one. The port of the last start when left out, or a free one when that is taken. */
  port?: number | null
}

/** State of the capture. */
export interface CaptureStartOutput {
  /** The proxy, or null while none runs. */
  proxy: ProxyOutput | null
  /** What applies to this project, also at the next start. Null when it cannot be read. */
  settings: CaptureSettings | null
}

/** Input of a command that needs none. */
export type CaptureStatusInput = Record<string, never>

/** State of the capture. */
export interface CaptureStatusOutput {
  /** The proxy, or null while none runs. */
  proxy: ProxyOutput | null
  /** What applies to this project, also at the next start. Null when it cannot be read. */
  settings: CaptureSettings | null
}

/** Input of a command that needs none. */
export type CaptureStopInput = Record<string, never>

/** State of the capture. */
export interface CaptureStopOutput {
  /** The proxy, or null while none runs. */
  proxy: ProxyOutput | null
  /** What applies to this project, also at the next start. Null when it cannot be read. */
  settings: CaptureSettings | null
}

/** Names one version. */
export interface ChainGetInput {
  /** The chain. */
  id: `chn_${string}`
  /** The version. */
  version: number
}

/** One version with its steps. */
export interface ChainGetOutput {
  /** The chain. */
  id: `chn_${string}`
  /** Name that was given with this version. */
  name: string
  /** Steps in order. A transform may be missing in this release. */
  steps: SavedStep[]
  /** The version. */
  version: number
}

/** Input of a command that needs none. */
export type ChainListInput = Record<string, never>

/** Every saved chain. */
export interface ChainListOutput {
  /** Chains, the one that was saved last first. */
  chains: ChainOutput[]
}

/** Input of a save. */
export interface ChainSaveInput {
  /** The latest version when the change began. Left out for a new chain. */
  after?: number | null
  /** The chain that gets another version. Left out for a new chain. */
  id?: `chn_${string}` | null
  /** Name, 1 to 100 characters. */
  name: string
  /** Steps in order. */
  steps: SavedStep[]
}

/** What was saved. */
export interface ChainSaveOutput {
  /** The chain. */
  id: `chn_${string}`
  /** The new version. */
  version: number
}

/** Names a chain. */
export interface ChainVersionsInput {
  /** The chain. */
  id: `chn_${string}`
}

/** Versions of a chain. */
export interface ChainVersionsOutput {
  /** Versions, the latest first. */
  versions: VersionOutput[]
}

/** Input of a command that needs none. */
export type DataFindInput = Record<string, never>

/** What is there. */
export interface DataFindOutput {
  /** Whether there is a certificate or its key. */
  has_authority: boolean
  /** Whether there are settings. That is always so while the engine runs. */
  has_settings: boolean
  /** Projects directly in the projects folder, with those that were deleted. */
  projects: number
  /** Full path of the projects folder. */
  projects_folder: string
  /** Whether that folder is a link. Projects behind it are neither counted nor removed. */
  projects_folder_is_link: boolean
  /** Entries in the keychain, without the key of the certificate. */
  secrets: number
}

/** Input of a removal. */
export interface DataRemoveInput {
  /** What to remove, and nothing else. */
  kinds: DataKind[]
}

/** What a removal left. */
export interface DataRemoveOutput {
  /** Whether a step failed. What it could not remove is in `left`. */
  has_failed: boolean
  /** What is there now. */
  left: Leftovers
  /** Whether the settings are removed when the app closes. */
  settings_on_exit: boolean
}

/** Input of a command that needs none. */
export type EngineQuitInput = Record<string, never>

/** Result of quitting. */
export interface EngineQuitOutput {
  /** Whether the engine is closing. */
  closing: boolean
}

/** Input of a command that needs none. */
export type EngineStatusInput = Record<string, never>

/** What the engine is doing. */
export interface EngineStatusOutput {
  /** Open connections to targets. */
  open_connections: number
  /** The open project. */
  project: OpenedProject | null
  /** Protocol version. */
  protocol: number
  /** Record of actions outside projects. */
  record: RecordCheck
  /** Whether a proxy looks up names itself, so that addresses cannot be checked. */
  reduced_checks: boolean
  /** Whether traffic was stopped at the start because the saved state could not be read. */
  stop_state_unreadable: boolean
  /** Whether target traffic is stopped. */
  stopped: boolean
  /** Requests counted against the budget since the engine started. */
  used_requests: number
  /** Engine version. */
  version: string
}

/** Input of pinning. */
export interface EvidencePinInput {
  /** The exchange. */
  exchange: `exc_${string}`
  /** Why it matters. */
  note?: string
}

/** Result of pinning. */
export interface EvidencePinOutput {
  /** Identifier of the evidence. */
  evidence: `evi_${string}`
}

/** Input of unpinning. */
export interface EvidenceUnpinInput {
  /** Identifier of the evidence. */
  evidence: `evi_${string}`
}

/** Result of pinning. */
export interface EvidenceUnpinOutput {
  /** Identifier of the evidence. */
  evidence: `evi_${string}`
}

/** Input of undo and redo. */
export interface HistoryRedoInput {
  /** Action to reverse, such as `act_...`. Without it, the caller's own last one. */
  action?: string | null
}

/** Result of undo and redo. */
export interface HistoryRedoOutput {
  /** Command whose change was reversed or repeated. */
  command: string
  /** Items that changed. */
  items: string[]
}

/** Input of undo and redo. */
export interface HistoryUndoInput {
  /** Action to reverse, such as `act_...`. Without it, the caller's own last one. */
  action?: string | null
}

/** Result of undo and redo. */
export interface HistoryUndoOutput {
  /** Command whose change was reversed or repeated. */
  command: string
  /** Items that changed. */
  items: string[]
}

/** One piece of the file. */
export interface ImportAddInput {
  /** The bytes as Base64, at most 2 MiB. */
  content: string
  /** Where the piece starts. Zero starts a new file. */
  offset: number
}

/** What has arrived. */
export interface ImportAddOutput {
  /** Bytes so far, which is where the next piece starts. */
  size: number
}

/** Which file, and how to read it. */
export interface ImportRunInput {
  /** Its format. */
  format?: ImportFormat
  /** Size of the whole file that was handed over. */
  size: number
}

/** What came out of the file. */
export interface ImportRunOutput {
  /** Requests that are in the project now. */
  added: number
  /** The format that was read. Null when the file could not be read to its end. */
  format: ImportFormat | null
  /** Kinds of things in the file that no message can hold. */
  left_out: Untrusted<LeftOut[]>
  /** How many further things were left out, beyond the list. */
  more_left_out: number
}

/** New content for one item. */
export interface InterceptAnswerInput {
  /** The new content, in the form that `intercept.get` gave. */
  content: Content
  /** Number of the item. */
  item: number
  /** The run that the list named. */
  run: `run_${string}`
}

/** What a decision did. */
export interface InterceptAnswerOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** Names waiting items. */
export interface InterceptDropInput {
  /** Numbers of the items. */
  items: number[]
  /** The run that the list named. */
  run: `run_${string}`
}

/** What a decision did. */
export interface InterceptDropOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** New content for one item. */
export interface InterceptEditInput {
  /** The new content, in the form that `intercept.get` gave. */
  content: Content
  /** Number of the item. */
  item: number
  /** The run that the list named. */
  run: `run_${string}`
}

/** What a decision did. */
export interface InterceptEditOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** Names waiting items. */
export interface InterceptForwardInput {
  /** Numbers of the items. */
  items: number[]
  /** The run that the list named. */
  run: `run_${string}`
}

/** What a decision did. */
export interface InterceptForwardOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** Names one waiting item. */
export interface InterceptGetInput {
  /** Number of the item. */
  item: number
  /** The run that the list named. */
  run: `run_${string}`
}

/** The content of one item. */
export interface InterceptGetOutput {
  /** The content, or its first 256 KiB when it is larger than 1 MiB. */
  content: Untrusted<Bytes>
  /** Whether the content is complete and can be edited in this form. */
  is_editable: boolean
  /** Whether it is HTTP/2. Its head is then one line `name: value` for each field, with an empty line before the body, and an edit has to have the same form. */
  is_http2: boolean
  /** What it is. */
  kind: ItemKind
}

/** Input of a command that needs none. */
export type InterceptListInput = Record<string, never>

/** Everything that waits. */
export interface InterceptListOutput {
  /** The items in the order in which they arrived, at most 500. */
  items: ItemOutput[]
  /** The run that the items belong to, or null while no proxy runs. */
  run: `run_${string}` | null
  /** How many wait in total. */
  total: number
}

/** A change that somebody other than the person proposes. */
export interface InterceptProposeInput {
  /** The new content, at most 8 KiB of text, because the person has to see all of it. */
  content: Content
  /** Number of the item. */
  item: number
  /** What the content is for. */
  purpose: Purpose
  /** The run that the list named. */
  run: `run_${string}`
}

/** What a decision did. */
export interface InterceptProposeOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** Input of a change to the switches. */
export interface InterceptSetInput {
  /** Traffic of these hosts never waits. The list replaces the one from before, and stays when left out. */
  skip_hosts?: string[] | null
  /** Which traffic waits from now on. */
  switches: SwitchSettings
  /** What happens to items that wait and whose switch is now off. Needed when there are some. */
  when_off?: LeftOver | null
}

/** What a decision did. */
export interface InterceptSetOutput {
  /** Items that were decided. */
  decided: number
  /** Items that no longer waited. */
  gone: number
}

/** Input of stopping a job. */
export interface JobCancelInput {
  /** The job. */
  id: `run_${string}`
}

/** Result of stopping a job. */
export interface JobCancelOutput {
  /** The job. */
  id: `run_${string}`
}

/** Input of a command that needs none. */
export type JobListInput = Record<string, never>

/** Commands that run now. */
export interface JobListOutput {
  /** Jobs, oldest first. */
  jobs: Job[]
}

/** Input of a command about one project. */
export interface ProjectArchiveInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectArchiveOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a command about one project. */
export interface ProjectCloseInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectCloseOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a command that creates a project. */
export interface ProjectCreateInput {
  /** Name. */
  name: string
}

/** One project. */
export interface ProjectCreateOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a command about one project. */
export interface ProjectDeleteInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectDeleteOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a permanent deletion. */
export interface ProjectDeleteForeverInput {
  /** The project. It must be deleted already. */
  id: `prj_${string}`
  /** Its exact name, typed by the person as a confirmation. */
  name: string
}

/** One project. */
export interface ProjectDeleteForeverOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a copy. */
export interface ProjectDuplicateInput {
  /** The project to copy. */
  id: `prj_${string}`
  /** Name of the copy. */
  name: string
}

/** One project. */
export interface ProjectDuplicateOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of the project list. */
export interface ProjectListInput {
  /** Whether to list the deleted projects instead. */
  deleted?: boolean | null
}

/** The projects in the projects folder. */
export interface ProjectListOutput {
  /** Projects, newest first. */
  projects: Listed[]
  /** Folders that hold a project that cannot be used. */
  unusable: Unusable[]
}

/** Input of a command about one project. */
export interface ProjectOpenInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectOpenOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a rename. */
export interface ProjectRenameInput {
  /** The project. */
  id: `prj_${string}`
  /** New name. */
  name: string
}

/** One project. */
export interface ProjectRenameOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a command about one project. */
export interface ProjectRestoreInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectRestoreOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of a command that needs none. */
export type ProjectStatusInput = Record<string, never>

/** State of the open project. */
export interface ProjectStatusOutput {
  /** Exchanges in the project. */
  exchanges: number
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
  /** Activity record. */
  record: RecordCheck
  /** Whether target traffic is stopped. */
  stopped: boolean
  /** Exchanges that the search index does not cover yet. Search still finds them. */
  waiting_for_index: number
}

/** Input of a command about one project. */
export interface ProjectUnarchiveInput {
  /** The project. */
  id: `prj_${string}`
}

/** One project. */
export interface ProjectUnarchiveOutput {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
}

/** Input of the check. */
export interface QueryCheckInput {
  /** Query text. */
  text: string
}

/** Result of the check. */
export interface QueryCheckOutput {
  /** The query in its usual form, when it is valid. */
  normalized: string | null
  /** Mistakes. Empty when it is valid. */
  problems: ProblemOutput[]
}

/** Input of the completion. */
export interface QueryCompleteInput {
  /** Place of the cursor, in UTF-16 units. */
  cursor: number
  /** Query text, which may be incomplete. */
  text: string
}

/** Ways to continue the query. */
export interface QueryCompleteOutput {
  /** The part that a suggestion replaces. */
  range: Range
  /** Suggestions, best first. */
  suggestions: CompletionOutput[]
}

/** A name for a branch. */
export interface ReplayBranchNameInput {
  /** The branch. */
  id: `rbr_${string}`
  /** Name of 1 to 100 characters. No other branch of the request may have it. */
  name: string
}

/** One branch. */
export interface ReplayBranchNameOutput {
  /** The branch. */
  branch: BranchOutput
}

/** Input of a check. */
export interface ReplayCheckInput {
  /** The draft. */
  draft: Draft
}

/** Result of a check. */
export interface ReplayCheckOutput {
  /** What would be sent. The request can come from captured traffic. */
  check: Untrusted<CheckedDraft>
}

/** Names a request. */
export interface ReplayDraftGetInput {
  /** The request. */
  id: `rtb_${string}`
}

/** A stored draft. */
export interface ReplayDraftGetOutput {
  /** The version that it continues. */
  base: `rvr_${string}` | null
  /** The draft. It can come from captured traffic. */
  draft: Untrusted<Draft>
  /** Grows with every change. A save names the one that it follows. */
  revision: number
}

/** Input of a save. */
export interface ReplayDraftSaveInput {
  /** The revision that it follows. */
  after: number
  /** The version that it continues. */
  base?: `rvr_${string}` | null
  /** The draft. */
  draft: Draft
  /** The request. */
  tab: `rtb_${string}`
}

/** What was saved. */
export interface ReplayDraftSaveOutput {
  /** The new revision. */
  revision: number
  /** The request with its new start. */
  tab: TabOutput
}

/** Changes of a group. What is left out stays. */
export interface ReplayGroupChangeInput {
  /** New color. */
  color?: Color | null
  /** The group. */
  id: `rgr_${string}`
  /** New name, 1 to 100 characters. */
  name?: string | null
}

/** One group. */
export interface ReplayGroupChangeOutput {
  /** The group. */
  group: GroupOutput
}

/** Which stored drafts to send, and how. */
export interface ReplayGroupCheckInput {
  /** How they follow each other. */
  order: GroupOrder
  /** Requests in order, at most 100. */
  tabs: `rtb_${string}`[]
}

/** What a group send would do. */
export interface ReplayGroupCheckOutput {
  /** One entry for each request, in order. */
  items: Untrusted<ItemCheck[]>
  /** Requests when every redirect that may be followed is followed. */
  most_requests: number
  /** Requests without redirects. */
  requests: number
}

/** A new group. */
export interface ReplayGroupCreateInput {
  /** Color. */
  color?: Color | null
  /** Name, 1 to 100 characters. */
  name: string
}

/** One group. */
export interface ReplayGroupCreateOutput {
  /** The group. */
  group: GroupOutput
}

/** Names a group. */
export interface ReplayGroupRemoveInput {
  /** The group. */
  id: `rgr_${string}`
}

/** Every open request. */
export interface ReplayGroupRemoveOutput {
  /** The request that was open last. */
  active: `rtb_${string}` | null
  /** Groups in the order in which they were made. */
  groups: GroupOutput[]
  /** What can be sent. */
  limits: ReplayLimits
  /** Requests in order. */
  tabs: TabOutput[]
}

/** Which stored drafts to send, and how. */
export interface ReplayGroupSendInput {
  /** How they follow each other. */
  order: GroupOrder
  /** Requests in order, at most 100. */
  tabs: `rtb_${string}`[]
}

/** Results of a group send. */
export interface ReplayGroupSendOutput {
  /** One entry for each request, in the order of the plan. */
  results: ItemResult[]
}

/** Input of a command that needs none. */
export type ReplayListInput = Record<string, never>

/** Every open request. */
export interface ReplayListOutput {
  /** The request that was open last. */
  active: `rtb_${string}` | null
  /** Groups in the order in which they were made. */
  groups: GroupOutput[]
  /** What can be sent. */
  limits: ReplayLimits
  /** Requests in order. */
  tabs: TabOutput[]
}

/** Input of a send. */
export interface ReplaySendInput {
  /** What to send. */
  draft: Draft
  /** The version that it follows. When that one has a successor, a new branch begins. */
  parent?: `rvr_${string}` | null
  /** The request that gets a new version. */
  tab: `rtb_${string}`
}

/** What became of a send. */
export interface ReplaySendOutput {
  /** Its branch. */
  branch: BranchOutput
  /** The new version. */
  version: ReplayVersionOutput
}

/** The request that is open. */
export interface ReplayTabActivateInput {
  /** The request, or null for none. */
  id?: `rtb_${string}` | null
}

/** The request that is open now. */
export interface ReplayTabActivateOutput {
  /** The request, or null for none. */
  active: `rtb_${string}` | null
}

/** Changes of a request in the list. What is left out stays. */
export interface ReplayTabChangeInput {
  /** New color. */
  color?: Color | null
  /** The request. */
  id: `rtb_${string}`
  /** Fields that a comparison leaves out, at most 200. */
  ignored?: string[] | null
  /** New name of 1 to 100 characters. An empty one takes the name away. */
  name?: string | null
}

/** One request. */
export interface ReplayTabChangeOutput {
  /** The request. */
  tab: TabOutput
}

/** Names a request. */
export interface ReplayTabCloseInput {
  /** The request. */
  id: `rtb_${string}`
}

/** Every open request. */
export interface ReplayTabCloseOutput {
  /** The request that was open last. */
  active: `rtb_${string}` | null
  /** Groups in the order in which they were made. */
  groups: GroupOutput[]
  /** What can be sent. */
  limits: ReplayLimits
  /** Requests in order. */
  tabs: TabOutput[]
}

/** Input of a new request. */
export interface ReplayTabCreateInput {
  /** Group that it belongs to. */
  group?: `rgr_${string}` | null
  /** Where it comes from. */
  origin: Origin
}

/** One request. */
export interface ReplayTabCreateOutput {
  /** The request. */
  tab: TabOutput
}

/** A new place for a request. */
export interface ReplayTabMoveInput {
  /** The request that it stands before, or null for the end. */
  before?: `rtb_${string}` | null
  /** Its group from now on, or null for none. */
  group?: `rgr_${string}` | null
  /** The request. */
  id: `rtb_${string}`
}

/** Every open request. */
export interface ReplayTabMoveOutput {
  /** The request that was open last. */
  active: `rtb_${string}` | null
  /** Groups in the order in which they were made. */
  groups: GroupOutput[]
  /** What can be sent. */
  limits: ReplayLimits
  /** Requests in order. */
  tabs: TabOutput[]
}

/** Names a request. */
export interface ReplayTabReopenInput {
  /** The request. */
  id: `rtb_${string}`
}

/** Every open request. */
export interface ReplayTabReopenOutput {
  /** The request that was open last. */
  active: `rtb_${string}` | null
  /** Groups in the order in which they were made. */
  groups: GroupOutput[]
  /** What can be sent. */
  limits: ReplayLimits
  /** Requests in order. */
  tabs: TabOutput[]
}

/** Input of a command that needs none. */
export type ReplayVariablesInput = Record<string, never>

/** Every variable. */
export interface ReplayVariablesOutput {
  /** Variables. All of them are generated for each send. */
  variables: KnownVariable[]
}

/** Names a version. */
export interface ReplayVersionGetInput {
  /** The version. */
  id: `rvr_${string}`
}

/** What was written for a version. */
export interface ReplayVersionGetOutput {
  /** The draft, with its variables as variables. */
  draft: Untrusted<Draft>
}

/** A name for a version. */
export interface ReplayVersionNameInput {
  /** The version. */
  id: `rvr_${string}`
  /** Name of 1 to 100 characters, or null for none. */
  name?: string | null
}

/** One version. */
export interface ReplayVersionNameOutput {
  /** The version. */
  version: ReplayVersionOutput
}

/** Input of a list of versions. */
export interface ReplayVersionsInput {
  /** Where the last page ended. */
  cursor?: string | null
  /** The request. */
  tab: `rtb_${string}`
}

/** One page of versions. */
export interface ReplayVersionsOutput {
  /** Every branch of the request. */
  branches: BranchOutput[]
  /** Versions in the order of sending. */
  versions: ReplayVersionOutput[]
}

/** Input of a command that needs none. */
export type RuleEndAllAllowedInput = Record<string, never>

/** How many rules ended. */
export interface RuleEndAllAllowedOutput {
  /** Rules that allowed something without asking and are gone. */
  ended: number
}

/** Input of ending a rule. */
export interface RuleEndAllowedInput {
  /** The rule, such as `apr_...`. */
  rule: string
}

/** The rule that ended. */
export interface RuleEndAllowedOutput {
  /** The rule. */
  rule: `apr_${string}`
}

/** Input without any field. */
export type RuleListAllowedInput = Record<string, never>

/** The rules that apply. */
export interface RuleListAllowedOutput {
  /** Rules, newest first. */
  rules: ListedRule[]
}

/** Input of a command that needs none. */
export type SandboxStatusInput = Record<string, never>

/** Whether outside programs can run here, and how they are held. */
export interface SandboxStatusOutput {
  /** What is held in each area, and what remains possible. */
  covers: SandboxCover[]
  /** Name of the method. Null when the isolation is not complete, and then no outside program runs at all. */
  method: string | null
  /** Why nothing can run. */
  problem: SandboxProblem | null
}

/** Input of the scope test. */
export interface ScopeExplainInput {
  /** Kind of test. A single manual request when left out. */
  kind?: Kind
  /** Address of the request, such as `https://app.example/api`. */
  url: string
}

/** Every check of the gate for one request. */
export interface ScopeExplainOutput {
  /** Checks in the order in which the gate runs them. */
  checks: ExplainedCheck[]
  /** The target after normalization. */
  target: string
  /** The overall answer. It is `unknown` when nothing blocks the request so far, because its address is only looked up when it is really sent. */
  verdict: Answer
}

/** What may be tested. An empty scope allows nothing. */
export interface ScopeSetInput {
  /** Kinds of test that the program bans. */
  banned?: Kind[]
  /** Rules for targets that must not be contacted. They always win. */
  exclude?: string[]
  /** When the permission to test ends. */
  expires?: Timestamp | null
  /** Headers that every request must carry. */
  headers?: HeaderSettings[]
  /** Times at which testing is allowed. Always, when left out. */
  hours?: HourSettings | null
  /** Rules for targets that may be tested, such as `*.example.com` or `https://app.example/api`. */
  include: string[]
}

/** The confirmed scope and limits. */
export interface ScopeSetOutput {
  /** When a person last confirmed the scope. Never, when it is missing. */
  confirmed: Timestamp | null
  /** How fast. */
  limits: LimitSettings
  /** What may be tested. */
  scope: ScopeSettings
}

/** Limits for target traffic. */
export interface ScopeSetLimitsInput {
  /** Requests at the same time for each host. */
  at_once: number
  /** Requests in total since the engine started. */
  budget?: number | null
  /** Open connections for each host. */
  connections: number
  /** Requests per second for each host. */
  per_second: number
  /** Requests at the same time for all hosts together. */
  total_at_once?: number | null
  /** Requests per second for all hosts together. */
  total_per_second?: number | null
}

/** The confirmed scope and limits. */
export interface ScopeSetLimitsOutput {
  /** When a person last confirmed the scope. Never, when it is missing. */
  confirmed: Timestamp | null
  /** How fast. */
  limits: LimitSettings
  /** What may be tested. */
  scope: ScopeSettings
}

/** Input of a command that needs none. */
export type ScopeShowInput = Record<string, never>

/** The confirmed scope and limits. */
export interface ScopeShowOutput {
  /** When a person last confirmed the scope. Never, when it is missing. */
  confirmed: Timestamp | null
  /** How fast. */
  limits: LimitSettings
  /** What may be tested. */
  scope: ScopeSettings
}

/** Input of a change to marks. */
export interface TrafficAnnotateInput {
  /** Notes to add. */
  add_notes?: string[]
  /** Tags to add. */
  add_tags?: string[]
  /** New color. It stays when left out. */
  color?: Color | null
  /** The exchanges to change, at most 500. */
  exchanges: `exc_${string}`[]
  /** Notes to remove, by their exact text. */
  remove_notes?: string[]
  /** Tags to remove. */
  remove_tags?: string[]
}

/** Result of a change to marks. */
export interface TrafficAnnotateOutput {
  /** Exchanges that are different now. */
  changed: `exc_${string}`[]
}

/** Input of reading how an exchange was carried. */
export interface TrafficDetailsInput {
  /** The exchange. */
  id: `exc_${string}`
}

/** How an exchange was carried. A null value was not recorded, unless its text says otherwise. */
export interface TrafficDetailsOutput {
  /** Whether the connection was protected. */
  is_encrypted: boolean | null
  /** Whether an earlier request had already used the connection. */
  is_reused: boolean | null
  /** How it ended: `complete`, `interrupted`, `dropped` or `failed`. Null while it runs, or when the engine stopped before its end. */
  outcome: string | null
  /** When each step was done. */
  timings: TimingsOutput | null
  /** The parts that a target or another program wrote. */
  traffic: Untrusted<DetailsText>
}

/** Input of finding text in one message. */
export interface TrafficFindInput {
  /** Whether to undo compression and transfer coding of the body first. */
  decoded?: boolean
  /** The exchange. */
  id: `exc_${string}`
  /** Whether `pattern` is a regular expression. `^` and `$` match at lines, and `\b` knows ASCII words only. */
  is_regex?: boolean
  /** Matches to return, at most 10000. */
  limit?: number | null
  /** Whether upper and lower case differ. */
  match_case?: boolean
  /** Text or regular expression, at most 4096 bytes. */
  pattern: string
  /** Which message. */
  side: SideInput
}

/** What was found. */
export interface TrafficFindOutput {
  /** Whether everything after the last match was searched too. It was not when the time was over, the body is very large, or its encoding is damaged. */
  is_whole: boolean
  /** Places in order. They never overlap. */
  matches: Place[]
  /** Whether there are more matches than the limit. */
  more: boolean
}

/** Input of reading one exchange. */
export interface TrafficGetInput {
  /** Part of a body to return with it. */
  body?: PartInput | null
  /** The exchange. */
  id: `exc_${string}`
}

/** One exchange. */
export interface TrafficGetOutput {
  /** The requested part of a body. */
  body: Part | null
  /** The response as the client got it, when that is not `response`. */
  delivered: MessageOutput | null
  /** Pins. */
  evidence: Pinned[]
  /** Notes. */
  notes: string[]
  /** What was sent. */
  request: MessageOutput | null
  /** What came back. */
  response: MessageOutput | null
  /** The same row as in a search. */
  row: Row
  /** The request as it was sent, when that is not `request`. */
  sent: MessageOutput | null
}

/** Input of reading header values for a table. */
export interface TrafficHeadersInput {
  /** The headers, at most 8. */
  columns: ColumnInput[]
  /** The exchanges, at most 500. */
  exchanges: `exc_${string}`[]
}

/** Header values. */
export interface TrafficHeadersOutput {
  /** One list per exchange in the order of the input, with one value per column. A repeated header is joined with commas. Values are cut after 256 bytes and then end with `…`. Control characters are replaced. A missing header or exchange gives null. */
  values: Untrusted<(string | null)[][]>
}

/** Input of reading messages. */
export interface TrafficMessagesInput {
  /** Only messages after this position. */
  after?: number
  /** The exchange that opened the conversation. */
  id: `exc_${string}`
  /** Messages to return, at most 200. */
  limit?: number | null
}

/** Messages of one exchange. */
export interface TrafficMessagesOutput {
  /** Whether the exchange has a conversation at all. */
  has_stream: boolean
  /** Whether it is closed. It also stays open in the record when the engine stopped before. */
  is_closed: boolean
  /** Messages in order. */
  messages: StreamedMessage[]
  /** Whether more follow. */
  more: boolean
}

/** Input of a command that needs none. */
export type TrafficResumeInput = Record<string, never>

/** Result of a change to the stop switch. */
export interface TrafficResumeOutput {
  /** Connections that were closed. */
  closed: number
  /** Whether target traffic is stopped now. */
  stopped: boolean
}

/** Input of a search. */
export interface TrafficSearchInput {
  /** Whether to count every match too. */
  count?: boolean
  /** Where the last page ended. */
  cursor?: string | null
  /** Rows to return, at most 500 for a person and 100 for others. */
  limit?: number | null
  /** Query text. Everything matches when it is empty. */
  query?: string | null
  /** Matches to pass over after the cursor. */
  skip?: number | null
  /** An order that replaces the one in the query. Send it again with every cursor. */
  sort?: SortInput | null
}

/** One page of rows. */
export interface TrafficSearchOutput {
  /** Whether the search index still catches up. The rows are complete either way. */
  indexing: boolean
  /** Whether later exchanges enter at the start of this order. */
  newest_first: boolean
  /** Matching exchanges in order. */
  rows: FoundRow[]
  /** Matches in the whole project, when the input asked for it. */
  total: Total | null
  /** Exchanges that could not be checked because a body is damaged. They may match too. */
  unreadable: `exc_${string}`[]
}

/** Input of a command that needs none. */
export type TrafficStopInput = Record<string, never>

/** Result of a change to the stop switch. */
export interface TrafficStopOutput {
  /** Connections that were closed. */
  closed: number
  /** Whether target traffic is stopped now. */
  stopped: boolean
}

/** One piece of an input. */
export interface TransformHoldInput {
  /** Size of all pieces before this one. */
  at: number
  /** What the first piece returned. Left out for the first piece. */
  held?: number | null
  /** The piece, at most 1 MiB. */
  piece: Content
}

/** An input that is held for ten minutes after its last use. */
export interface TransformHoldOutput {
  /** Name of the input for `transform.run`. */
  held: number
  /** Size of all pieces together. */
  size: number
}

/** Input of a command that needs none. */
export type TransformListInput = Record<string, never>

/** Every transform. */
export interface TransformListOutput {
  /** Whether `transform.run` accepts keys from a person. */
  keys: boolean
  /** Largest input of a run in bytes. */
  max_input: number
  /** Most steps of a run. */
  max_steps: number
  /** Transforms in order of name. */
  transforms: TransformOutput[]
}

/** Input of a read. */
export interface TransformReadInput {
  /** Number of bytes, at most 1 MiB. */
  length: number
  /** First byte. */
  offset: number
  /** Name of the run. */
  run: number
  /** Step, counted from zero. */
  step: number
}

/** A range of an output. */
export interface TransformReadOutput {
  /** The range. It is shorter than asked for at the end of the output. */
  output: Untrusted<Bytes>
  /** Size of the whole output. */
  size: number
}

/** Input of a run. */
export interface TransformRunInput {
  /** What to start with. */
  input: RunSource
  /** Keys for this run. Only a person can give them, and they are never stored. */
  keys?: KeyInput[]
  /** Steps in order. Each works on the output of the one before. */
  steps: StepInput[]
}

/** Outputs of a run. */
export interface TransformRunOutput {
  /** The step that failed. Later ones did not run. */
  failure: Failure | null
  /** Name of the run for `transform.read`. Missing when its outputs are too large to be held. */
  run: number | null
  /** Output of each step that finished. */
  steps: StepOutput[]
}

/** Input of the suggestions. */
export interface TransformSuggestInput {
  /** What to look at. */
  input: Content
}

/** Transforms that may fit. */
export interface TransformSuggestOutput {
  /** Suggestions, best first. */
  suggestions: SuggestionOutput[]
}

/** A successful result. */
export interface Reply {
  /** Identifies the call in the activity record. */
  action: `act_${string}`
  /** Structured result of the command. */
  data: unknown
  /** Identifies the job. */
  job: `run_${string}`
  /** Where the next page starts. */
  next_cursor?: string | null
  /** Objects that were created or changed. */
  objects: string[]
  /** Always `true`. */
  ok: boolean
  /** Short plain summary. */
  summary: string
  /** Things to know. */
  warnings: string[]
}

/** What would happen if a call were made now. */
export interface Forecast {
  /** The action. */
  action: Description
  /** Whether it would run, ask or be refused. */
  outlook: Outlook
}

/** Something the interface should know. Its JSON form is what the interface receives. */
export type Notice =
  /** The engine can be used, or not. After every `State::Ready` the interface must read everything again, because it may be a new engine. */
  | {
      state: State
    }
  /** An event from the engine. */
  | {
      event: Event
    }
  /** A call of the interface waits for a person. It can come again for the same call, because an action that changed is asked again. */
  | {
      asking: Asked
    }
  /** The person closes the app while commands run, and the app waits for their decision. */
  | {
      leaving: Unfinished
    }

/** What a command can affect. Every command declares exactly one class. */
export type PermissionClass =
  /** Reads project data. */
  | "read"
  /** Changes local data and can be undone. */
  | "write"
  /** Sends traffic to a target. */
  | "send"
  /** Reveals a secret, or changes scope or permissions. */
  | "sensitive"
  /** Changes state on a target or deletes data for good. */
  | "destructive"

/** Input and output of every command. */
export interface Commands {
  "activity.search": {
    input: ActivitySearchInput
    output: ActivitySearchOutput
  }
  "approval.answer": {
    input: ApprovalAnswerInput
    output: ApprovalAnswerOutput
  }
  "approval.list": { input: ApprovalListInput; output: ApprovalListOutput }
  "approval.question": {
    input: ApprovalQuestionInput
    output: ApprovalQuestionOutput
  }
  "approval.wait": { input: ApprovalWaitInput; output: ApprovalWaitOutput }
  "capture.authority": {
    input: CaptureAuthorityInput
    output: CaptureAuthorityOutput
  }
  "capture.replace_authority": {
    input: CaptureReplaceAuthorityInput
    output: CaptureReplaceAuthorityOutput
  }
  "capture.set": { input: CaptureSetInput; output: CaptureSetOutput }
  "capture.start": { input: CaptureStartInput; output: CaptureStartOutput }
  "capture.status": { input: CaptureStatusInput; output: CaptureStatusOutput }
  "capture.stop": { input: CaptureStopInput; output: CaptureStopOutput }
  "chain.get": { input: ChainGetInput; output: ChainGetOutput }
  "chain.list": { input: ChainListInput; output: ChainListOutput }
  "chain.save": { input: ChainSaveInput; output: ChainSaveOutput }
  "chain.versions": { input: ChainVersionsInput; output: ChainVersionsOutput }
  "data.find": { input: DataFindInput; output: DataFindOutput }
  "data.remove": { input: DataRemoveInput; output: DataRemoveOutput }
  "engine.quit": { input: EngineQuitInput; output: EngineQuitOutput }
  "engine.status": { input: EngineStatusInput; output: EngineStatusOutput }
  "evidence.pin": { input: EvidencePinInput; output: EvidencePinOutput }
  "evidence.unpin": { input: EvidenceUnpinInput; output: EvidenceUnpinOutput }
  "history.redo": { input: HistoryRedoInput; output: HistoryRedoOutput }
  "history.undo": { input: HistoryUndoInput; output: HistoryUndoOutput }
  "import.add": { input: ImportAddInput; output: ImportAddOutput }
  "import.run": { input: ImportRunInput; output: ImportRunOutput }
  "intercept.answer": {
    input: InterceptAnswerInput
    output: InterceptAnswerOutput
  }
  "intercept.drop": { input: InterceptDropInput; output: InterceptDropOutput }
  "intercept.edit": { input: InterceptEditInput; output: InterceptEditOutput }
  "intercept.forward": {
    input: InterceptForwardInput
    output: InterceptForwardOutput
  }
  "intercept.get": { input: InterceptGetInput; output: InterceptGetOutput }
  "intercept.list": { input: InterceptListInput; output: InterceptListOutput }
  "intercept.propose": {
    input: InterceptProposeInput
    output: InterceptProposeOutput
  }
  "intercept.set": { input: InterceptSetInput; output: InterceptSetOutput }
  "job.cancel": { input: JobCancelInput; output: JobCancelOutput }
  "job.list": { input: JobListInput; output: JobListOutput }
  "project.archive": {
    input: ProjectArchiveInput
    output: ProjectArchiveOutput
  }
  "project.close": { input: ProjectCloseInput; output: ProjectCloseOutput }
  "project.create": { input: ProjectCreateInput; output: ProjectCreateOutput }
  "project.delete": { input: ProjectDeleteInput; output: ProjectDeleteOutput }
  "project.delete_forever": {
    input: ProjectDeleteForeverInput
    output: ProjectDeleteForeverOutput
  }
  "project.duplicate": {
    input: ProjectDuplicateInput
    output: ProjectDuplicateOutput
  }
  "project.list": { input: ProjectListInput; output: ProjectListOutput }
  "project.open": { input: ProjectOpenInput; output: ProjectOpenOutput }
  "project.rename": { input: ProjectRenameInput; output: ProjectRenameOutput }
  "project.restore": {
    input: ProjectRestoreInput
    output: ProjectRestoreOutput
  }
  "project.status": { input: ProjectStatusInput; output: ProjectStatusOutput }
  "project.unarchive": {
    input: ProjectUnarchiveInput
    output: ProjectUnarchiveOutput
  }
  "query.check": { input: QueryCheckInput; output: QueryCheckOutput }
  "query.complete": { input: QueryCompleteInput; output: QueryCompleteOutput }
  "replay.branch_name": {
    input: ReplayBranchNameInput
    output: ReplayBranchNameOutput
  }
  "replay.check": { input: ReplayCheckInput; output: ReplayCheckOutput }
  "replay.draft_get": {
    input: ReplayDraftGetInput
    output: ReplayDraftGetOutput
  }
  "replay.draft_save": {
    input: ReplayDraftSaveInput
    output: ReplayDraftSaveOutput
  }
  "replay.group_change": {
    input: ReplayGroupChangeInput
    output: ReplayGroupChangeOutput
  }
  "replay.group_check": {
    input: ReplayGroupCheckInput
    output: ReplayGroupCheckOutput
  }
  "replay.group_create": {
    input: ReplayGroupCreateInput
    output: ReplayGroupCreateOutput
  }
  "replay.group_remove": {
    input: ReplayGroupRemoveInput
    output: ReplayGroupRemoveOutput
  }
  "replay.group_send": {
    input: ReplayGroupSendInput
    output: ReplayGroupSendOutput
  }
  "replay.list": { input: ReplayListInput; output: ReplayListOutput }
  "replay.send": { input: ReplaySendInput; output: ReplaySendOutput }
  "replay.tab_activate": {
    input: ReplayTabActivateInput
    output: ReplayTabActivateOutput
  }
  "replay.tab_change": {
    input: ReplayTabChangeInput
    output: ReplayTabChangeOutput
  }
  "replay.tab_close": {
    input: ReplayTabCloseInput
    output: ReplayTabCloseOutput
  }
  "replay.tab_create": {
    input: ReplayTabCreateInput
    output: ReplayTabCreateOutput
  }
  "replay.tab_move": { input: ReplayTabMoveInput; output: ReplayTabMoveOutput }
  "replay.tab_reopen": {
    input: ReplayTabReopenInput
    output: ReplayTabReopenOutput
  }
  "replay.variables": {
    input: ReplayVariablesInput
    output: ReplayVariablesOutput
  }
  "replay.version_get": {
    input: ReplayVersionGetInput
    output: ReplayVersionGetOutput
  }
  "replay.version_name": {
    input: ReplayVersionNameInput
    output: ReplayVersionNameOutput
  }
  "replay.versions": {
    input: ReplayVersionsInput
    output: ReplayVersionsOutput
  }
  "rule.end_all_allowed": {
    input: RuleEndAllAllowedInput
    output: RuleEndAllAllowedOutput
  }
  "rule.end_allowed": {
    input: RuleEndAllowedInput
    output: RuleEndAllowedOutput
  }
  "rule.list_allowed": {
    input: RuleListAllowedInput
    output: RuleListAllowedOutput
  }
  "sandbox.status": { input: SandboxStatusInput; output: SandboxStatusOutput }
  "scope.explain": { input: ScopeExplainInput; output: ScopeExplainOutput }
  "scope.set": { input: ScopeSetInput; output: ScopeSetOutput }
  "scope.set_limits": {
    input: ScopeSetLimitsInput
    output: ScopeSetLimitsOutput
  }
  "scope.show": { input: ScopeShowInput; output: ScopeShowOutput }
  "traffic.annotate": {
    input: TrafficAnnotateInput
    output: TrafficAnnotateOutput
  }
  "traffic.details": {
    input: TrafficDetailsInput
    output: TrafficDetailsOutput
  }
  "traffic.find": { input: TrafficFindInput; output: TrafficFindOutput }
  "traffic.get": { input: TrafficGetInput; output: TrafficGetOutput }
  "traffic.headers": {
    input: TrafficHeadersInput
    output: TrafficHeadersOutput
  }
  "traffic.messages": {
    input: TrafficMessagesInput
    output: TrafficMessagesOutput
  }
  "traffic.resume": { input: TrafficResumeInput; output: TrafficResumeOutput }
  "traffic.search": { input: TrafficSearchInput; output: TrafficSearchOutput }
  "traffic.stop": { input: TrafficStopInput; output: TrafficStopOutput }
  "transform.hold": { input: TransformHoldInput; output: TransformHoldOutput }
  "transform.list": { input: TransformListInput; output: TransformListOutput }
  "transform.read": { input: TransformReadInput; output: TransformReadOutput }
  "transform.run": { input: TransformRunInput; output: TransformRunOutput }
  "transform.suggest": {
    input: TransformSuggestInput
    output: TransformSuggestOutput
  }
}
