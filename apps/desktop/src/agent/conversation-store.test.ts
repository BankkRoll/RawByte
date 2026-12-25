import { beforeEach, describe, expect, it, vi } from "vitest"

import { message, textPart, u } from "@/gallery/agent/sample-messages"

import { applyEvent, ConversationStore } from "./conversation-store.ts"
import type {
  ChatSource,
  Conversation,
  ConversationEvent,
  ConversationState,
} from "./source.ts"

const state: ConversationState = {
  title: u("Test"),
  run: { kind: "idle" },
  obstacle: null,
  model: null,
  usage: null,
  queue: [],
  permissions: { mode: "ask", rules: [] },
  approvals: [],
  questions: [],
  reviews: null,
  coverage: null,
  suggestions: [],
}
const conversation: Conversation = {
  id: "cnv_1",
  state,
  messages: [
    message(1, "person", [textPart("p", "Hello")]),
    message(2, "agent", [textPart("x", "One")]),
  ],
}

describe("applyEvent", () => {
  it("adds text to the part it names and leaves every other object alone", () => {
    const next = applyEvent(conversation, {
      kind: "text",
      message: "msg_2",
      part: "x",
      more: " two",
    })
    expect(next?.messages[1]?.parts[0]).toMatchObject({ text: u("One two") })
    expect(next?.messages[0]).toBe(conversation.messages[0])
    expect(next?.state).toBe(state)
  })

  it("adds text to the last step of reasoning", () => {
    const step = (text: string) => ({ title: null, text: u(text) })
    const before = applyEvent(conversation, {
      kind: "part",
      message: "msg_2",
      part: {
        kind: "reasoning",
        id: "r",
        steps: [step("a"), step("b")],
        is_running: true,
        duration_ms: null,
      },
    })
    const after = applyEvent(before, {
      kind: "text",
      message: "msg_2",
      part: "r",
      more: "c",
    })
    expect(after?.messages[1]?.parts[1]).toMatchObject({
      steps: [step("a"), step("bc")],
    })
  })

  it("replaces, adds and cuts messages", () => {
    const changed = message(2, "agent", [])
    const added = message(3, "person", [])
    let next = applyEvent(conversation, { kind: "message", message: changed })
    next = applyEvent(next, { kind: "message", message: added })
    expect(next?.messages.map(({ id }) => id)).toEqual([
      "msg_1",
      "msg_2",
      "msg_3",
    ])
    expect(next?.messages[1]).toBe(changed)
    next = applyEvent(next, { kind: "cut", from: "msg_2" })
    expect(next?.messages).toHaveLength(1)
  })

  it("drops events about things it does not know", () => {
    const event = {
      kind: "text",
      message: "msg_9",
      part: "x",
      more: "!",
    } as const
    expect(applyEvent(conversation, event)).toBe(conversation)
    expect(applyEvent(null, event)).toBeNull()
  })
})

describe("ConversationStore", () => {
  let hear: (event: ConversationEvent) => void
  const end = vi.fn()
  const source = {
    watch: (_: string, listener: typeof hear) => {
      hear = listener
      hear({ kind: "snapshot", conversation })
      return end
    },
  } as unknown as ChatSource
  const text = (more: string) =>
    hear({ kind: "text", message: "msg_2", part: "x", more })

  beforeEach(() => {
    vi.useFakeTimers()
    end.mockClear()
    return () => vi.useRealTimers()
  })

  it("draws many pieces of text once, and in their order", () => {
    const store = new ConversationStore(source, "cnv_1")
    const listener = vi.fn()
    store.subscribe(listener)
    listener.mockClear()
    for (let count = 0; count < 100; count += 1) text(".")
    expect(listener).not.toHaveBeenCalled()
    hear({ kind: "state", state: { ...state, run: { kind: "stopping" } } })
    expect(listener).toHaveBeenCalledTimes(1)
    expect(store.get()?.messages[1]?.parts[0]).toMatchObject({
      text: u(`One${".".repeat(100)}`),
    })
    text("!")
    vi.runAllTimers()
    expect(listener).toHaveBeenCalledTimes(2)
  })

  it("does not change the events it was given", () => {
    const store = new ConversationStore(source, "cnv_1")
    store.subscribe(() => undefined)
    const first = {
      kind: "text",
      message: "msg_2",
      part: "x",
      more: "a",
    } as const satisfies ConversationEvent
    hear(first)
    text("b")
    expect(first.more).toBe("a")
  })

  it("stops with its last listener, and says why a conversation is closed", () => {
    const store = new ConversationStore(source, "cnv_1")
    const leave = store.subscribe(() => undefined)
    const leaveToo = store.subscribe(() => undefined)
    hear({ kind: "closed", reason: "It was deleted." })
    expect(store.getClosed()).toBe("It was deleted.")
    leave()
    expect(end).not.toHaveBeenCalled()
    leaveToo()
    expect(end).toHaveBeenCalledTimes(1)
  })
})
