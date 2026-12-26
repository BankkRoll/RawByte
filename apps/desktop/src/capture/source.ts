/**
 * What the proxy and intercept need from the engine.
 *
 * Everything inside `untrusted_content` was written by a target or by traffic: show it only through
 * `UntrustedText`.
 */
import type {
  CaptureSettings,
  InterceptListOutput,
  ItemKind,
  ItemOutput,
  LeftOver,
  ProxyOutput,
  PublicAuthority,
  SwitchSettings,
} from "@rawbyte/protocol"

import type { ApprovalSource, OpenApproval } from "@/approval/source"

export type {
  CaptureSettings,
  ItemKind,
  ItemOutput,
  LeftOver,
  ProxyOutput,
  PublicAuthority,
  SwitchSettings,
}

/** Names one run of the proxy. A decision repeats it, so that it cannot reach a later run. */
export type RunId = ProxyOutput["run"]

/** Whether the proxy runs, and what applies to it. */
export interface CaptureState {
  /** The proxy, or null while none runs. */
  proxy: ProxyOutput | null
  /** What applies to the project, or null when it cannot be read. */
  settings: CaptureSettings | null
  /** Whether all target traffic is stopped. */
  isStopped: boolean
}

/** Everything that waits for a decision. */
export type WaitingList = InterceptListOutput

/** The content of one waiting item. */
export interface WaitingContent {
  bytes: Uint8Array
  /** Whether the bytes are complete and can be changed in this form. */
  isEditable: boolean
  /** Whether each field is a line `name: value`, as HTTP/2 has no text of its own. */
  isHttp2: boolean
}

/** What a decision did. Items that no longer waited were not decided. */
export interface Decided {
  decided: number
  gone: number
}

/**
 * The proxy of the open project. Every method rejects with an `Error` whose message can be shown.
 */
export interface CaptureSource {
  /** Answers the questions that `replaceAuthority` and `resumeAll` ask. */
  approvals: ApprovalSource
  state: () => Promise<CaptureState>
  items: () => Promise<WaitingList>
  item: (run: RunId, item: number) => Promise<WaitingContent>
  /**
   * Starts the proxy.
   *
   * @param port The only port to use. Null takes the one of the last start, or a free one.
   * @returns What the person should know, such as that the port is another one.
   */
  start: (port: number | null) => Promise<string[]>
  stop: () => Promise<void>
  /** Chooses which hosts are not captured, and whether browsing outside the scope is counted. */
  set: (
    settings: Pick<CaptureSettings, "pass_through" | "records_outside">
  ) => Promise<void>
  /** Chooses which traffic waits. Without `whenOff` it fails while an item would be let go. */
  hold: (
    switches: SwitchSettings,
    whenOff: LeftOver | null,
    skipHosts?: readonly string[]
  ) => Promise<void>
  forward: (run: RunId, items: readonly number[]) => Promise<Decided>
  drop: (run: RunId, items: readonly number[]) => Promise<Decided>
  /** Sends these bytes in place of what waits. */
  edit: (run: RunId, item: number, bytes: Uint8Array) => Promise<Decided>
  /** Gives the browser these bytes as the response, and sends nothing to the server. */
  answer: (run: RunId, item: number, bytes: Uint8Array) => Promise<Decided>
  /** The public part of the certificate authority, or null before the first start. */
  authority: () => Promise<PublicAuthority | null>
  /** Creates another authority. The person is asked first. */
  replaceAuthority: (
    onAsked: (id: OpenApproval["id"]) => void
  ) => Promise<PublicAuthority | null>
  /** Ends every connection to a target at once, and the proxy with them. */
  stopAll: () => Promise<{ closed: number }>
  /** Allows target traffic again. The person is asked first. */
  resumeAll: (onAsked: (id: OpenApproval["id"]) => void) => Promise<void>
  /**
   * Hears that something may have changed.
   *
   * @returns A function that ends it.
   */
  watch: (hear: () => void) => () => void
}
