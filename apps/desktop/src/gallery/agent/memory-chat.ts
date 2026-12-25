/** A chat that keeps everything in memory, for development and tests. It connects to nothing. */
import type {
  Attachment,
  ChatSource,
  Confirmation,
  Conversation,
  ConversationEvent,
  ConversationId,
  ConversationState,
  ConversationSummary,
  Decision,
  EvidenceLink,
  Message,
  ModelList,
  Question,
} from "@/agent/source"

import {
  HOSTILE_MESSAGES,
  longConversation,
  message,
  MODELS,
  RUN_MESSAGES,
  textPart,
  TOOL_MESSAGE,
  u,
  USAGE,
} from "./sample-messages"

const ANSWER =
  "The order endpoint compares the **session** with nothing.\n\nI would test these next:\n\n1. `PATCH /v1/orders/1042` as Buyer B\n2. `DELETE /v1/orders/1042` as Buyer B\n\nBoth change data, so I ask first."
const PIECE_EVERY_MS = 25
const PAGE = 20

type Kept = Conversation & {
  updated: number
  parent: ConversationId | null
}

/** The memory chat with controls for tests. */
export type MemoryChat = ChatSource & {
  /** What was asked for, such as links that were opened. */
  log: string[]
  confirm: (confirmation: Confirmation) => void
  ask: (question: Question) => void
  change: (state: Partial<ConversationState>) => void
  setModels: (models: ModelList) => void
  /** Writes an answer in pieces, one per interval. */
  stream: (text: string, size: number, every?: number) => Promise<void>
  close: (reason: string) => void
}

const newState = (): ConversationState => ({
  title: u(""),
  run: { kind: "idle" },
  obstacle: null,
  model: {
    provider: "keyed",
    model: "sample-large-2",
    effort: "medium",
    thinking: true,
  },
  usage: null,
  queue: [],
  permissions: { mode: "ask", rules: [] },
  confirmations: [],
  questions: [],
  suggestions: [
    "Map the API and list what needs a login",
    "Check whether one account can read the data of another",
    "Explain the last failed request",
  ],
})

/** Creates the chat. The first conversation is open. */
export function createMemoryChat({
  first = "run",
  length = 5_000,
}: { first?: string; length?: number } = {}): MemoryChat {
  const kept = new Map<ConversationId, Kept>()
  const listeners = new Map<
    ConversationId,
    Set<(event: ConversationEvent) => void>
  >()
  const historyListeners = new Set<() => void>()
  const modelListeners = new Set<() => void>()
  const log: string[] = []
  let models = MODELS
  let counter = 1_000_000
  const next = () => (counter += 1)

  const add = (
    id: ConversationId,
    title: string,
    messages: Message[],
    more: Partial<ConversationState> = {},
    age = 0
  ) =>
    kept.set(id, {
      id,
      messages,
      state: { ...newState(), title: u(title), ...more },
      updated: Date.now() - age * 86_400_000,
      parent: null,
    })
  add("cnv_run", "Order access between buyers", [...RUN_MESSAGES], {
    usage: USAGE,
    permissions: {
      mode: "auto_in_scope",
      rules: [
        {
          id: "rul_1",
          words: "Replay GET requests to api.sample.test below /v1/orders/.",
          holder: "Rawbyte agent",
          created: Date.now(),
          ends: null,
          uses: 3,
          max_uses: 20,
        },
      ],
    },
  })
  add("cnv_tools", "Results of every kind", [TOOL_MESSAGE], {}, 1)
  add("cnv_hostile", "Hostile <b>content</b> \u202e", HOSTILE_MESSAGES, {}, 3)
  add("cnv_empty", "Nothing yet", [], {}, 4)
  add("cnv_long", "Long conversation", longConversation(length), {}, 30)

  const order = () =>
    [...kept.values()].toSorted(
      (left, right) =>
        Number(right.id === `cnv_${first}`) -
          Number(left.id === `cnv_${first}`) || right.updated - left.updated
    )
  const get = (id: ConversationId): Kept => {
    const found = kept.get(id)
    if (!found) throw new Error("The conversation does not exist.")
    return found
  }
  const tell = (id: ConversationId, event: ConversationEvent) => {
    for (const hear of listeners.get(id) ?? []) hear(event)
  }
  const tellHistory = () => {
    for (const changed of historyListeners) changed()
  }
  const setState = (id: ConversationId, change: Partial<ConversationState>) => {
    const conversation = get(id)
    conversation.state = { ...conversation.state, ...change }
    tell(id, { kind: "state", state: conversation.state })
    tellHistory()
  }
  const put = (id: ConversationId, changed: Message) => {
    const { messages } = get(id)
    const place = messages.findIndex((one) => one.id === changed.id)
    messages[place < 0 ? messages.length : place] = changed
    tell(id, { kind: "message", message: changed })
  }

  const stream = (
    id: ConversationId,
    text: string,
    size: number,
    every: number
  ) =>
    new Promise<void>((resolve) => {
      const answer = message(next(), "agent", [textPart("x", "")], {
        time: Date.now(),
        state: { kind: "streaming" },
      })
      put(id, answer)
      setState(id, { run: { kind: "running", since: Date.now() } })
      let at = 0
      const write = () => {
        const { run } = get(id).state
        const isOver = at >= text.length
        if (isOver || run.kind === "stopping") {
          put(id, {
            ...answer,
            parts: [textPart("x", text.slice(0, at))],
            state: { kind: isOver ? "complete" : "stopped" },
          })
          setState(id, { run: { kind: "idle" } })
          resolve()
          const [following, ...queue] = get(id).state.queue
          if (following) {
            setState(id, { queue })
            void source.send(id, following)
          }
          return
        }
        const more = text.slice(at, at + size)
        at += size
        tell(id, { kind: "text", message: answer.id, part: "x", more })
        setTimeout(write, every)
      }
      write()
    })

  const decide = (id: ConversationId, decision: Omit<Decision, "time">) => {
    put(
      id,
      message(next(), "agent", [
        {
          kind: "decision",
          id: "e",
          decision: { ...decision, time: Date.now() },
        },
      ])
    )
  }
  const holderOf = (test: (state: ConversationState) => boolean) => {
    const found = [...kept.values()].find(({ state }) => test(state))
    if (!found) throw new Error("This was already answered.")
    return found
  }
  const current = () => {
    const [found] = order()
    if (!found) throw new Error("There is no conversation.")
    return found.id
  }

  const source: MemoryChat = {
    log,
    confirm: (confirmation) => {
      const id = current()
      setState(id, {
        confirmations: [...get(id).state.confirmations, confirmation],
      })
    },
    ask: (question) => {
      const id = current()
      setState(id, { questions: [...get(id).state.questions, question] })
    },
    change: (state) => setState(current(), state),
    setModels: (changed) => {
      models = changed
      for (const hear of modelListeners) hear()
    },
    stream: (text, size, every = PIECE_EVERY_MS) =>
      stream(current(), text, size, every),
    close: (reason) => tell(current(), { kind: "closed", reason }),

    conversations: async ({ text, cursor }) => {
      const wanted = text.toLowerCase()
      const found = order().filter(({ state }) =>
        state.title.untrusted_content.toLowerCase().includes(wanted)
      )
      const start = Number(cursor ?? 0)
      const end = start + PAGE
      return Promise.resolve({
        conversations: found
          .slice(start, end)
          .map(
            ({
              id,
              state,
              updated,
              messages,
              parent,
            }): ConversationSummary => ({
              id,
              title: state.title,
              updated,
              messages: messages.length,
              activity:
                state.confirmations.length + state.questions.length > 0
                  ? "waiting"
                  : state.run.kind === "idle"
                    ? "idle"
                    : "running",
              parent,
            })
          ),
        next: end < found.length ? String(end) : null,
      })
    },
    watchConversations: (changed) => {
      historyListeners.add(changed)
      return () => historyListeners.delete(changed)
    },
    create: async (mode) => {
      const id: ConversationId = `cnv_${next()}`
      add(id, "", [], { permissions: { mode, rules: [] } })
      tellHistory()
      return Promise.resolve(id)
    },
    rename: async (id, title) => {
      setState(id, { title: u(title) })
      return Promise.resolve()
    },
    remove: async (id) => {
      kept.delete(id)
      tellHistory()
      return Promise.resolve()
    },
    branch: async (id, checkpoint) => {
      const { messages, state } = get(id)
      const copy: ConversationId = `cnv_${next()}`
      const end = messages.findIndex(({ parts }) =>
        parts.some((part) => part.id === checkpoint)
      )
      add(copy, state.title.untrusted_content, messages.slice(0, end + 1))
      get(copy).parent = id
      tellHistory()
      return Promise.resolve(copy)
    },
    watch: (id, hear) => {
      const own = listeners.get(id) ?? new Set()
      listeners.set(id, own.add(hear))
      const { messages, state } = get(id)
      hear({
        kind: "snapshot",
        conversation: { id, state, messages: [...messages] },
      })
      return () => own.delete(hear)
    },
    find: async (id, text) => {
      const wanted = text.toLowerCase()
      return Promise.resolve(
        get(id)
          .messages.filter(({ parts }) =>
            parts.some(
              (part) =>
                part.kind === "text" &&
                part.text.untrusted_content.toLowerCase().includes(wanted)
            )
          )
          .map((one) => one.id)
      )
    },

    send: async (id, draft) => {
      const { state } = get(id)
      if (draft.text === "fail") throw new Error("The engine is busy.")
      if (state.run.kind !== "idle") {
        const queued = { id: `que_${next()}`, ...draft }
        setState(id, { queue: [...state.queue, queued] })
        return Promise.resolve()
      }
      put(
        id,
        message(next(), "person", [textPart("p", draft.text)], {
          time: Date.now(),
          attachments: draft.attachments,
        })
      )
      void stream(id, ANSWER, 6, PIECE_EVERY_MS)
      return Promise.resolve()
    },
    edit: async (id, from, text) => {
      const conversation = get(id)
      const place = conversation.messages.findIndex((one) => one.id === from)
      conversation.messages.length = Math.max(place, 0)
      tell(id, { kind: "cut", from })
      return source.send(id, { text, attachments: [] })
    },
    retry: async (id, from) => {
      const conversation = get(id)
      const place = conversation.messages.findIndex((one) => one.id === from)
      conversation.messages.length = Math.max(place, 0)
      tell(id, { kind: "cut", from })
      void stream(id, ANSWER, 6, PIECE_EVERY_MS)
      return Promise.resolve()
    },
    stop: async (id) => {
      setState(id, { run: { kind: "stopping" } })
      return Promise.resolve()
    },
    setQueue: async (id, entries) => {
      const { queue } = get(id).state
      setState(id, {
        queue: entries.flatMap((entry) =>
          queue.filter((one) => one.id === entry)
        ),
      })
      return Promise.resolve()
    },

    answerPlan: async (id, version, answer) => {
      log.push(`plan ${version} ${answer.approve}`)
      const { messages } = get(id)
      for (const one of messages) {
        const parts = one.parts.map((part) =>
          part.kind === "plan" && part.plan.version === version
            ? {
                ...part,
                plan: {
                  ...part.plan,
                  state: answer.approve
                    ? ("approved" as const)
                    : ("declined" as const),
                },
              }
            : part
        )
        if (one.parts.some(({ kind }) => kind === "plan"))
          put(id, { ...one, parts })
      }
      return Promise.resolve()
    },
    answerConfirmation: async (id, answer) => {
      const { id: holder, state } = holderOf(({ confirmations }) =>
        confirmations.some((one) => one.id === id)
      )
      log.push(`confirmation ${id} ${JSON.stringify(answer)}`)
      const asked = state.confirmations.find((one) => one.id === id)
      setState(holder, {
        confirmations: state.confirmations.filter((one) => one.id !== id),
      })
      decide(holder, {
        sentence: asked?.sentence ?? "",
        answer:
          answer.choice === "once"
            ? "allowed_once"
            : answer.choice === "kind"
              ? "allowed_kind"
              : "declined",
        detail: answer.choice === "decline" ? answer.message : null,
      })
      return Promise.resolve()
    },
    answerQuestion: async (id, answer) => {
      const { id: holder, state } = holderOf(({ questions }) =>
        questions.some((one) => one.id === id)
      )
      log.push(`question ${id} ${JSON.stringify(answer)}`)
      setState(holder, {
        questions: state.questions.filter((one) => one.id !== id),
      })
      return Promise.resolve()
    },

    attachable: async (kind, text) =>
      Promise.resolve(
        Array.from({ length: 12 }, (_, index): Attachment => {
          const name = {
            exchange: `GET /v1/orders/${1040 + index}`,
            finding: `Finding ${index + 1}`,
            file: `src/orders/file-${index + 1}.ts`,
          }[kind]
          return {
            kind,
            id: `${kind}-${index}`,
            label: u(name),
            tokens: 120 * (index + 1),
          }
        }).filter(({ label }) =>
          label.untrusted_content.toLowerCase().includes(text.toLowerCase())
        )
      ),
    preview: async (_, draft) =>
      Promise.resolve({
        destination: "api.sample.test",
        is_local: false,
        tokens: 1_840,
        sections: [
          { title: "Your message", text: u(draft.text), removed: [] },
          ...draft.attachments.map(({ label }) => ({
            title: "Attached from the project",
            text: u(
              `${label.untrusted_content} HTTP/1.1\nHost: api.sample.test\nAuthorization: [removed: bearer token]\nCookie: [removed: cookie]`
            ),
            removed: [
              { kind: "bearer token", count: 1 },
              { kind: "cookie", count: 1 },
            ],
          })),
        ],
      }),
    removeContext: async (id, item) => {
      const { usage } = get(id).state
      if (usage) {
        setState(id, {
          usage: {
            ...usage,
            items: usage.items.filter((one) => one.id !== item),
          },
        })
      }
      return Promise.resolve()
    },

    models: async () => Promise.resolve(models),
    watchModels: (changed) => {
      modelListeners.add(changed)
      return () => modelListeners.delete(changed)
    },
    chooseModel: async (id, model) => {
      setState(id, { model })
      return Promise.resolve()
    },
    setLocalOnly: async (isOn) => {
      source.setModels({ ...models, is_local_only: isOn })
      return Promise.resolve()
    },
    setMode: async (id, mode) => {
      const { permissions } = get(id).state
      setState(id, { permissions: { ...permissions, mode } })
      return Promise.resolve()
    },
    revokeRule: async (id, rule) => {
      const { permissions } = get(id).state
      setState(id, {
        permissions: {
          ...permissions,
          rules: permissions.rules.filter((one) => one.id !== rule),
        },
      })
      return Promise.resolve()
    },

    openEvidence: (link: EvidenceLink) => {
      log.push(`evidence ${link.kind} ${link.id}`)
    },
    takeOver: (draft) => {
      log.push(`draft ${draft.kind}`)
    },
    openAddress: async (address) => {
      log.push(`address ${address}`)
      return Promise.resolve()
    },
  }
  return source
}
