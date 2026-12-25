/**
 * What the Permissions page of the settings shows and changes.
 *
 * Taking a permission away works at once. Giving more is always asked inline.
 */
import type { AgentMode, Decision, Untrusted } from "@/agent/source"
import type { Time } from "@/approval/source"

/** One standing permission. */
export interface PermissionRule {
  id: string
  /** The rule in words, written by the engine. */
  words: string
  /** Who may use it, such as `Rawbyte agent` or the name of an outside tool. */
  holder: Untrusted<string>
  /** Where it holds. Empty when only its words limit it. */
  targets: Untrusted<string>[]
  created: Time
  /** Null when it ends with the run. */
  ends: Time | null
  uses: number
  /** Null when only the time limits it. */
  max_uses: number | null
}

/** An outside tool that is connected, such as an MCP client. */
export interface ConnectedClient {
  id: string
  name: Untrusted<string>
  mode: AgentMode
  connected: Time
}

/** One answer that a person gave, or that nobody gave in time. */
export interface LatestAnswer {
  id: string
  time: Time
  requester: Untrusted<string>
  /** The engine's own description of the action. */
  sentence: string
  answer: Decision["answer"]
}

/** Reads and ends permissions. */
export interface PermissionsSource {
  /** Newest first. */
  rules: () => Promise<PermissionRule[]>
  endRule: (id: string) => Promise<void>
  endAllRules: () => Promise<void>
  /** Newest first. */
  answers: () => Promise<LatestAnswer[]>
  /** Null while the engine cannot tell which tools are connected. */
  clients: (() => Promise<ConnectedClient[]>) | null
  /** Hears when something has to be read again. Returns a function that ends it. */
  watch: (changed: () => void) => () => void
}
