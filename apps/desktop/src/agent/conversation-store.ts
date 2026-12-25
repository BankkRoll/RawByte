import type {
  ChatSource,
  Conversation,
  ConversationEvent,
  ConversationId,
  Message,
  Part,
} from "./source.ts"

/** Text arrives in many small pieces. Drawing 30 times a second looks the same as drawing each. */
const DRAW_EVERY_MS = 33

/**
 * Applies one event. Everything that did not change stays the same object.
 *
 * Events about unknown messages or parts are dropped, because the snapshot after a lost connection
 * brings them again.
 */
export function applyEvent(
  old: Conversation | null,
  event: ConversationEvent
): Conversation | null {
  if (event.kind === "snapshot") return event.conversation
  if (old === null) return null
  switch (event.kind) {
    case "state":
      return { ...old, state: event.state }
    case "message": {
      const place = placeOf(old.messages, event.message.id)
      const messages = [...old.messages]
      messages[place < 0 ? messages.length : place] = event.message
      return { ...old, messages }
    }
    case "closed":
      return old
    case "cut": {
      const place = placeOf(old.messages, event.from)
      return place < 0
        ? old
        : { ...old, messages: old.messages.slice(0, place) }
    }
    case "part":
      return withMessage(old, event.message, (message) => {
        const place = message.parts.findIndex(({ id }) => id === event.part.id)
        const parts = [...message.parts]
        parts[place < 0 ? parts.length : place] = event.part
        return { ...message, parts }
      })
    case "text":
      return withMessage(old, event.message, (message) => ({
        ...message,
        parts: message.parts.map((part) =>
          part.id === event.part ? longer(part, event.more) : part
        ),
      }))
  }
}

/** Looks from the end, because almost every event is about the newest message. */
function placeOf(messages: readonly Message[], id: Message["id"]): number {
  return messages.findLastIndex((message) => message.id === id)
}

function withMessage(
  old: Conversation,
  id: Message["id"],
  change: (message: Message) => Message
): Conversation {
  const place = placeOf(old.messages, id)
  const message = old.messages[place]
  if (!message) return old
  const messages = [...old.messages]
  messages[place] = change(message)
  return { ...old, messages }
}

function longer(part: Part, more: string): Part {
  if (part.kind === "text") {
    return {
      ...part,
      text: { untrusted_content: part.text.untrusted_content + more },
    }
  }
  if (part.kind !== "reasoning") return part
  const last = part.steps.at(-1)
  if (!last) return part
  const text = { untrusted_content: last.text.untrusted_content + more }
  return { ...part, steps: [...part.steps.slice(0, -1), { ...last, text }] }
}

/** Holds one open conversation and tells React when there is something new to draw. */
export class ConversationStore {
  #conversation: Conversation | null = null
  #closed: string | null = null
  #waiting: ConversationEvent[] = []
  #timer: ReturnType<typeof setTimeout> | null = null
  #listeners = new Set<() => void>()
  #end: (() => void) | null = null
  readonly #source: ChatSource
  readonly #id: ConversationId

  constructor(source: ChatSource, id: ConversationId) {
    this.#source = source
    this.#id = id
  }

  /** Watches the source while at least one listener is there. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    this.#end ??= this.#source.watch(this.#id, this.#hear)
    return () => {
      this.#listeners.delete(listener)
      if (this.#listeners.size > 0) return
      this.#end?.()
      this.#end = null
      if (this.#timer !== null) clearTimeout(this.#timer)
      this.#timer = null
      this.#waiting = []
    }
  }

  /** The conversation as it was last drawn, or null before the first snapshot. */
  readonly get = (): Conversation | null => this.#conversation

  /** Why nothing more will come, or null while the conversation is open. */
  readonly getClosed = (): string | null => this.#closed

  readonly #hear = (event: ConversationEvent) => {
    const last = this.#waiting.at(-1)
    if (
      event.kind === "text" &&
      last?.kind === "text" &&
      last.message === event.message &&
      last.part === event.part
    ) {
      last.more += event.more
    } else this.#waiting.push({ ...event })
    if (event.kind === "text")
      this.#timer ??= setTimeout(this.#flush, DRAW_EVERY_MS)
    else this.#flush()
  }

  readonly #flush = () => {
    if (this.#timer !== null) clearTimeout(this.#timer)
    this.#timer = null
    for (const event of this.#waiting) {
      if (event.kind === "closed") this.#closed = event.reason
      if (event.kind === "snapshot") this.#closed = null
    }
    this.#conversation = this.#waiting.reduce(applyEvent, this.#conversation)
    this.#waiting = []
    for (const listener of this.#listeners) listener()
  }
}
