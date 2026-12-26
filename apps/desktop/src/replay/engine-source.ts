/**
 * Connects the Replay screen to the engine.
 *
 * SECURITY: nothing here decides what may be sent. The engine asks its gate about the final bytes
 * of every request, whatever a check said before.
 */
import {
  type CallOptions,
  type Client,
  type CommandName,
  type DecisionOutput,
  type Draft as EngineDraft,
  EngineError,
  type GroupOutput,
  type Input,
  type Notice,
  type ProjectId,
  type ReplayVersionOutput,
  type TabOutput,
  type Topic,
} from "@rawbyte/protocol"

import type { ApprovalSource } from "@/approval/source"
import { t } from "@/messages"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { isMarkColor, type MarkColor } from "@/traffic/marks"
import { readBytes } from "@/traffic/message-document"

import {
  type Decision,
  type Draft,
  DraftConflict,
  type Group,
  type ReplayLimits,
  type ReplaySource,
  type Run,
  type SendEvent,
  SendRefused,
  type Tab,
  type TabId,
  type Version,
  type Workspace,
} from "./source"

/**
 * What the engine can send, which `replay.list` names too. The screen needs it before it has read
 * anything.
 */
const LIMITS: ReplayLimits = {
  message: 1_048_576,
  protocols: ["http1", "http2"],
  orders: ["sequence", "parallel", "one_connection"],
  conversations: [],
  redirects: 20,
}

/** Shortest time between two readings of the list, in milliseconds. */
const QUIET = 250

/** Why nothing was sent, by the engine's code. Every other code is a failure and no refusal. */
const REFUSALS: Partial<
  Record<EngineError["details"]["code"], SendRefused["kind"]>
> = {
  out_of_scope: "scope",
  limit_reached: "limit",
  approval_invalid: "declined",
  permission_denied: "declined",
  cancelled: "declined",
  invalid_input: "message",
  too_large: "message",
  not_found: "message",
}

/**
 * Makes a source from a connection.
 *
 * @param client - The engine.
 * @param project - The open project. Create another source when another one is opened.
 * @param approvals - Answers what a send asks.
 */
export function engineReplay(
  client: Pick<Client, "call" | "watch">,
  project: ProjectId,
  approvals: ApprovalSource
): ReplaySource {
  /** How many versions of each request the screen was told about. */
  const versionsOf = new Map<TabId, number>()
  const listeners = new Set<(tab: TabId | null) => void>()

  const call = async <Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options: Omit<CallOptions, "project"> = {}
  ) => {
    const { data, next_cursor: cursor } = await client.call(command, input, {
      ...options,
      project,
    })
    return { data, cursor: cursor ?? null }
  }

  const toWorkspace = ({
    groups,
    tabs,
    active,
  }: {
    groups: GroupOutput[]
    tabs: TabOutput[]
    active: TabId | null
  }): Workspace => {
    for (const { id, versions } of tabs) {
      const known = versionsOf.get(id)
      versionsOf.set(id, versions)
      if (known !== undefined && known < versions) {
        for (const hear of listeners) hear(id)
      }
    }
    return { groups: groups.map(toGroup), tabs: tabs.map(toTab), active }
  }

  /** Remembers a version that the screen gets with the answer of its own send. */
  const toOwnVersion = (tab: TabId, output: ReplayVersionOutput): Version => {
    if (versionsOf.get(tab) === output.number - 1) {
      versionsOf.set(tab, output.number)
    }
    return toVersion(output)
  }

  /** Starts work that a person can stop. Its answer still comes, with what had left. */
  const start = <Result>(
    hear: (event: SendEvent) => void,
    work: (options: Omit<CallOptions, "project">) => Promise<Result>
  ): Run<Result> => {
    const stopping = new AbortController()
    const done = work({
      stop: stopping.signal,
      onAsked: (id) => {
        const sentence = t("send.question")
        hear({ kind: "asks", approval: { id, sentence, choices: ["once"] } })
      },
    }).catch(refuse)
    return {
      done,
      cancel: () =>
        stopping.abort(new SendRefused("declined", t("send.stoppedEarly"))),
    }
  }

  return {
    limits: LIMITS,
    approvals,
    load: async (signal) =>
      toWorkspace((await call("replay.list", {}, { signal })).data),
    setActive: async (id) => {
      await call("replay.tab_activate", { id })
    },
    createTab: async (origin, group) => {
      const { data } = await call("replay.tab_create", { origin, group })
      return toTab(data.tab)
    },
    changeTab: async (id, { name, color, ignored }) => {
      const { data } = await call("replay.tab_change", {
        id,
        ...(name !== undefined && { name: name ?? "" }),
        ...(color !== undefined && { color: color ?? "none" }),
        ...(ignored !== undefined && { ignored: [...ignored] }),
      })
      return toTab(data.tab)
    },
    moveTab: async (id, group, before) => {
      const { data } = await call("replay.tab_move", { id, group, before })
      return toWorkspace(data)
    },
    closeTab: async (id) => {
      await call("replay.tab_close", { id })
    },
    reopenTab: async (id) =>
      toWorkspace((await call("replay.tab_reopen", { id })).data),
    createGroup: async (name, color) => {
      const { data } = await call("replay.group_create", { name, color })
      return toGroup(data.group)
    },
    changeGroup: async (id, { name, color }) => {
      const { data } = await call("replay.group_change", {
        id,
        ...(name !== undefined && { name }),
        ...(color !== undefined && { color: color ?? "none" }),
      })
      return toGroup(data.group)
    },
    removeGroup: async (id) =>
      toWorkspace((await call("replay.group_remove", { id })).data),

    readDraft: async (id, signal) => {
      const { data } = await call("replay.draft_get", { id }, { signal })
      const { draft, revision, base } = data
      return { draft: toDraft(draft.untrusted_content), revision, base }
    },
    saveDraft: async (tab, draft, base, after) => {
      const input = { tab, draft: fromDraft(draft), base, after }
      try {
        const { data } = await call("replay.draft_save", input)
        return { tab: toTab(data.tab), revision: data.revision }
      } catch (error) {
        if (error instanceof EngineError && error.details.code === "conflict") {
          throw new DraftConflict(error.message)
        }
        throw error
      }
    },
    check: async (draft, signal) => {
      const input = { draft: fromDraft(draft) }
      const { data } = await call("replay.check", input, { signal })
      const { message, variables, decision, ...rest } =
        data.check.untrusted_content
      return {
        ...rest,
        message: message && {
          bytes: readBytes(message.bytes),
          marks: message.marks,
        },
        variables: variables.map((variable) => ({
          ...variable,
          is_secret: false,
        })),
        decision: toDecision(decision),
      }
    },
    send: (tab, draft, parent, hear) =>
      start(hear, async (options) => {
        const input = { tab, draft: fromDraft(draft), parent }
        const { data } = await call("replay.send", input, options)
        return { version: toOwnVersion(tab, data.version), branch: data.branch }
      }),

    versions: async (tab, cursor, signal) => {
      const input = { tab, cursor }
      const page = await call("replay.versions", input, { signal })
      return {
        versions: page.data.versions.map(toVersion),
        branches: page.data.branches,
        next_cursor: page.cursor,
      }
    },
    readVersion: async (id, signal) => {
      const { data } = await call("replay.version_get", { id }, { signal })
      return toDraft(data.draft.untrusted_content)
    },
    nameVersion: async (id, name) =>
      toVersion((await call("replay.version_name", { id, name })).data.version),
    nameBranch: async (id, name) =>
      (await call("replay.branch_name", { id, name })).data.branch,
    // The engine sends no conversations, so there is none to read.
    frames: () => Promise.resolve({ frames: [], next_cursor: null }),

    checkGroup: async ({ tabs, order }, signal) => {
      const input = { tabs: [...tabs], order }
      const { data } = await call("replay.group_check", input, { signal })
      return {
        items: data.items.untrusted_content.map((item) => ({
          ...item,
          decision: toDecision(item.decision),
        })),
        requests: data.requests,
        most_requests: data.most_requests,
      }
    },
    sendGroup: ({ tabs, order }, hear) =>
      start(hear, async (options) => {
        const input = { tabs: [...tabs], order }
        const { data } = await call("replay.group_send", input, options)
        const results = data.results.map(({ tab, version, refused }) => ({
          tab,
          version: version && toOwnVersion(tab, version),
          refused,
        }))
        for (const result of results) hear({ kind: "result", result })
        return results
      }),

    identities: () => Promise.resolve([]),
    variables: async (signal) => {
      const { data } = await call("replay.variables", {}, { signal })
      return data.variables.map(({ name, example }) => ({
        name,
        origin: "generated",
        is_secret: false,
        value: example,
      }))
    },
    watch: (hear, hearRules) => {
      listeners.add(hear)
      let isOver = false
      let stop: (() => void) | undefined
      let timer: ReturnType<typeof setTimeout> | undefined
      client
        .watch((notice) => {
          if (isOver) return
          if (concerns(notice, ["scope", "engine"])) hearRules?.()
          if (timer !== undefined || !concerns(notice, ["replay"])) return
          // Each stored draft causes a notice, also those of this window.
          timer = setTimeout(() => {
            timer = undefined
            hear(null)
          }, QUIET)
        })
        .then((stopListening) => {
          stop = stopListening
          if (isOver) stopListening()
        })
        // Without notices the screen still works. It then only misses other windows.
        .catch(() => undefined)
      return () => {
        isOver = true
        clearTimeout(timer)
        listeners.delete(hear)
        stop?.()
      }
    },
  }
}

/** Whether something of these topics may have changed. */
function concerns(notice: Notice, topics: readonly Topic[]): boolean {
  if ("state" in notice) return notice.state.state === "ready"
  if (!("event" in notice)) return false
  const { event } = notice
  return (
    event.kind === "missed" ||
    (event.kind === "changed" && topics.includes(event.topic))
  )
}

/** Says in the words of the screen why a send had no result. */
function refuse(error: unknown): never {
  if (!(error instanceof EngineError)) throw error
  const { code, reason, sent } = error.details
  if (sent !== "nothing") throw new Error(t("send.mayHaveLeft", { reason }))
  const kind = REFUSALS[code]
  throw kind === undefined ? error : new SendRefused(kind, reason)
}

const toColor = (color: string | null): MarkColor | null =>
  isMarkColor(color) ? color : null

const toGroup = ({ id, name, color }: GroupOutput): Group => ({
  id,
  name,
  color: toColor(color),
})

const toTab = ({ id, group, name, color, ignored, start }: TabOutput): Tab => ({
  id,
  group,
  name,
  color: toColor(color),
  ignored,
  ...start.untrusted_content,
})

const toVersion = ({ traffic, ...version }: ReplayVersionOutput): Version => ({
  ...version,
  ...traffic.untrusted_content,
  conversation: null,
})

const toDecision = ({ hosts, ...decision }: DecisionOutput): Decision => ({
  ...decision,
  // The name is only looked up when the request is really sent.
  address: null,
  hosts: hosts.map(({ reason, ...host }) => ({
    ...host,
    reason: reason ?? "",
  })),
})

const toDraft = ({ message, ...draft }: EngineDraft): Draft => ({
  ...draft,
  message: readBytes(message),
  identity: null,
  conversation: null,
})

/**
 * Writes a draft for the engine.
 *
 * @throws A {@link SendRefused} for what the engine cannot send. Leaving it out would send another
 *   request than the one on the screen.
 */
function fromDraft({
  message,
  identity,
  conversation,
  ...draft
}: Draft): EngineDraft {
  if (identity !== null || conversation !== null) {
    throw new SendRefused("message", t("send.unsupported"))
  }
  return {
    ...draft,
    message: { encoding: "base64", text: writeBytes(message, "base64") },
  }
}
