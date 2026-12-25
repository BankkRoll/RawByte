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

/** The overall answer. */
export type Answer = "allowed" | "blocked" | "unknown"

/** Value of a parameter. */
export type Argument =
  /** A whole number. */
  | number
  /** On or off. */
  | boolean
  /** Text. */
  | string

/** Who did something. */
export interface Author {
  /** `user`, `script`, `pack`, `agent` or `mcp_client`. */
  kind: string
  /** Name or identifier, when the kind has one. */
  name: string | null
}

/** Exact bytes in a form that JSON can carry. */
export interface Bytes {
  /** How to read `text`. */
  encoding: Encoding
  /** The content. */
  text: string
}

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

/** The answer. */
export type ChoiceInput =
  /** Allow this action one time. */
  | "once"
  /** Allow this exact action until the run ends. */
  | "this_run"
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

/** One action in plain language. Secrets are replaced by their labels. */
export interface Description {
  /** Command name. */
  command: string
  /** Values that a target or an agent may control. */
  details: ShownDetail[]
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
  /** Exact targets, which a target or an agent may control. */
  targets: string[]
  /** Note that the action cannot be reversed. */
  undo_note: string | null
}

/** One value below the question. */
export interface Detail {
  /** Label from the command. */
  label: string
  /** The value. */
  value: Untrusted<string>
}

/** How bytes are written as text. */
export type Encoding =
  /** The text is the exact content. */
  | "text"
  /** The content is not plain text, so it is written as Base64. */
  | "base64"

/** How an action ended. */
export type Ended = "ok" | "error" | "refused"

/** One entry. */
export interface EntryOutput {
  /** Action. The start and the end of one action share it. */
  action: `act_${string}`
  /** Who acted. */
  actor: Author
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

/** A failed step. */
export interface Failure {
  /** What went wrong. */
  reason: string
  /** Step, counted from zero. */
  step: number
  /** Transform. */
  transform: string
}

/** A correction. */
export interface FixOutput {
  /** What to replace. */
  range: Range
  /** The new text. */
  text: string
}

/** A header that the program requires. */
export interface HeaderSettings {
  /** Name. */
  name: string
  /** Value. */
  value: string
}

/** Testing hours in one time zone. */
export interface HourSettings {
  /** Periods in which testing is allowed. */
  windows: WindowSettings[]
  /** Time zone name, such as `Europe/Berlin`. */
  zone: string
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

/** The open project in short. */
export interface OpenedProject {
  /** Identifier. */
  id: `prj_${string}`
  /** Name. */
  name: string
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

/** One parameter. */
export interface ParamOutput {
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

/** One question. */
export interface Question {
  /** Who wants to act. */
  actor: Actor
  /** When it was asked. */
  asked: Timestamp
  /** Command name. */
  command: string
  /** Values that a target or an agent may control. */
  details: Detail[]
  /** Identifier for the answer. */
  id: `apr_${string}`
  /** Whether the answer can cover the rest of the run. */
  offers_run: boolean
  /** Why it needs an answer. */
  reasons: string[]
  /** Number of requests. */
  requests: number
  /** Risk of the action. */
  risk: Risk
  /** Run that the action belongs to. */
  run: `run_${string}` | null
  /** Exact type of the secret that would be revealed. */
  secret: string | null
  /** The command's own description of the action. */
  sentence: string
  /** Exact targets. */
  targets: Untrusted<string>[]
  /** Note that the action cannot be reversed. */
  undo_note: string | null
}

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

/** Whether anything reached a target before the failure. */
export type SentState =
  /** Nothing left the machine. */
  | "nothing"
  /** Some or all bytes were sent. */
  | "sent"
  /** The engine cannot tell. */
  | "unknown"

/** One value below the sentence. */
export interface ShownDetail {
  /** Fixed label from the command. */
  label: string
  /** Value that a target or an agent may control. */
  untrusted_content: string
}

/** One of the two messages. */
export type SideInput = "request" | "response"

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

/** One suggestion. */
export interface SuggestionOutput {
  /** `low`, `medium` or `high`. */
  confidence: string
  /** What was noticed. */
  reason: string
  /** Name of the transform. */
  transform: string
}

/** Milliseconds since the Unix epoch, in UTC. */
export type Timestamp = number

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
  /** The activity record. */
  | "activity"
  /** Open questions. */
  | "approvals"
  /** Running jobs. */
  | "jobs"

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

/** A folder that cannot be used. */
export interface Unusable {
  /** Name of the folder. */
  folder: string
  /** Why. */
  reason: string
}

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
  /** The question. */
  id: `apr_${string}`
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

/** Every open question. */
export interface ApprovalListOutput {
  /** Questions, oldest first. */
  approvals: Question[]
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
  /** Where the last page ended. */
  cursor?: string | null
  /** Rows to return, at most 500 for a person and 100 for others. */
  limit?: number | null
  /** Query text. Everything matches when it is empty. */
  query?: string | null
}

/** One page of rows. */
export interface TrafficSearchOutput {
  /** Whether the search index still catches up. The rows are complete either way. */
  indexing: boolean
  /** Matching exchanges in order. */
  rows: Row[]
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

/** Input of a command that needs none. */
export type TransformListInput = Record<string, never>

/** Every transform. */
export interface TransformListOutput {
  /** Transforms in order of name. */
  transforms: TransformOutput[]
}

/** Input of a run. */
export interface TransformRunInput {
  /** What to start with. */
  input: Content
  /** Steps in order. Each works on the output of the one before. */
  steps: StepInput[]
}

/** Outputs of a run. */
export interface TransformRunOutput {
  /** The step that failed. Later ones did not run. */
  failure: Failure | null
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
  "engine.quit": { input: EngineQuitInput; output: EngineQuitOutput }
  "engine.status": { input: EngineStatusInput; output: EngineStatusOutput }
  "evidence.pin": { input: EvidencePinInput; output: EvidencePinOutput }
  "evidence.unpin": { input: EvidenceUnpinInput; output: EvidenceUnpinOutput }
  "history.redo": { input: HistoryRedoInput; output: HistoryRedoOutput }
  "history.undo": { input: HistoryUndoInput; output: HistoryUndoOutput }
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
  "traffic.get": { input: TrafficGetInput; output: TrafficGetOutput }
  "traffic.resume": { input: TrafficResumeInput; output: TrafficResumeOutput }
  "traffic.search": { input: TrafficSearchInput; output: TrafficSearchOutput }
  "traffic.stop": { input: TrafficStopInput; output: TrafficStopOutput }
  "transform.list": { input: TransformListInput; output: TransformListOutput }
  "transform.run": { input: TransformRunInput; output: TransformRunOutput }
  "transform.suggest": {
    input: TransformSuggestInput
    output: TransformSuggestOutput
  }
}
