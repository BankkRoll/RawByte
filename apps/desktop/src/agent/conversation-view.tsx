import * as React from "react"
import {
  ArrowsOutSimpleIcon,
  ListIcon,
  MagnifyingGlassIcon,
  PlusIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Conversation as Thread } from "@rawbyte/ui/components/ai/conversation"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Suggestions } from "@rawbyte/ui/components/ai/suggestion"
import type { ThreadHandle } from "@rawbyte/ui/hooks/use-thread"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { a } from "@/messages/agent"
import { EmptyState, LoadingState } from "@/states/screen-states"

import type { AgentState } from "./agent-context"
import { AddressDialog } from "./address-dialog"
import { type Chat, ChatContext, reasonOf } from "./chat-context"
import { Composer, EMPTY_DRAFT } from "./composer"
import { ConversationMenu } from "./conversation-menu"
import { ConversationStore } from "./conversation-store"
import { FindBar } from "./find-bar"
import { MessageView } from "./message-view"
import { pointerIn } from "./pointer"
import { RunOverview } from "./run-overview"
import type {
  Conversation,
  ConversationId,
  MessageDraft,
  MessageId,
} from "./source"
import { useNow } from "./use-now"
import { placeAwayFrom, type Waiting, waitingNow } from "./waiting"
import { WaitingPlace } from "./waiting-place"

/** What the surroundings of a conversation decide. */
export type ConversationFrame = {
  /** Shows the history, or undefined while it is beside the conversation. */
  onShowHistory: (() => void) | undefined
  /** Opens the conversation in the center, or undefined when it is there. */
  onOpenFull: (() => void) | undefined
  hasOverview: boolean
  onNew: () => void
  /** Opens the settings for models and limits. */
  onSettings: () => void
}

/** One conversation. Give it the identifier as its key. */
export function ConversationView({
  agent,
  id,
  frame,
}: {
  agent: AgentState
  id: ConversationId
  frame: ConversationFrame
}) {
  const { source, drafts } = agent
  const store = React.useMemo(
    () => new ConversationStore(source, id),
    [source, id]
  )
  const conversation = React.useSyncExternalStore(store.subscribe, store.get)
  const closed = React.useSyncExternalStore(store.subscribe, store.getClosed)
  const [problem, setProblem] = React.useState<string | null>(null)
  const [address, setAddress] = React.useState<string | null>(null)

  const chat = React.useMemo<Chat>(
    () => ({
      source,
      attempt: (call) => {
        call.catch((error: unknown) => setProblem(reasonOf(error)))
      },
      askAddress: setAddress,
      openEvidence: (link) => source.openEvidence(link),
    }),
    [source]
  )

  if (closed !== null) {
    return <EmptyState title={a("chat.closed")} description={closed} />
  }
  if (conversation === null) return <LoadingState name={a("chat.loading")} />
  return (
    <ChatContext value={chat}>
      <OpenConversation
        agent={agent}
        conversation={conversation}
        frame={frame}
        firstDraft={drafts.get(id) ?? EMPTY_DRAFT}
        onDraftChange={(draft) => drafts.set(id, draft)}
        problem={problem}
        onProblemChange={setProblem}
      />
      {address !== null && (
        <AddressDialog
          address={address}
          onClose={() => setAddress(null)}
          onOpen={() => chat.attempt(source.openAddress(address))}
        />
      )}
    </ChatContext>
  )
}

function OpenConversation({
  agent,
  conversation,
  frame,
  firstDraft,
  onDraftChange,
  problem,
  onProblemChange,
}: {
  agent: AgentState
  conversation: Conversation
  frame: ConversationFrame
  firstDraft: MessageDraft
  onDraftChange: (draft: MessageDraft) => void
  problem: string | null
  onProblemChange: (problem: string | null) => void
}) {
  const { id, state, messages } = conversation
  const now = useNow()
  const thread = React.useRef<ThreadHandle>(null)
  const area = React.useRef<HTMLDivElement>(null)
  const card = React.useRef<HTMLElement>(null)
  const input = React.useRef<HTMLTextAreaElement>(null)
  const [draft, setDraft] = React.useState(firstDraft)
  const [isFinding, setIsFinding] = React.useState(false)
  const [match, setMatch] = React.useState<MessageId | null>(null)
  const [shownId, setShownId] = React.useState<string | null>(null)

  const waiting = waitingNow(shownId, state.confirmations, state.questions)
  const waitingId = waiting?.value.id ?? null
  if (waitingId !== shownId) setShownId(waitingId)

  const { wish, grant } = agent
  React.useEffect(() => {
    if (!wish) return
    const place = wish.target === "waiting" ? card.current : null
    ;(place ?? input.current)?.focus()
    grant()
  }, [wish, grant])

  const change = (next: MessageDraft) => {
    setDraft(next)
    onDraftChange(next)
  }
  const show = (message: MessageId) => thread.current?.scrollTo(message)
  const keys = React.useMemo(() => messages.map((one) => one.id), [messages])
  const canChange = state.run.kind === "idle"
  const isStreaming = messages.at(-1)?.state.kind === "streaming"

  return (
    <div className="flex size-full min-h-0 min-w-0">
      <div className="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
        <Header
          conversation={conversation}
          frame={frame}
          isFinding={isFinding}
          onFindChange={(isOn) => {
            setIsFinding(isOn)
            if (!isOn) setMatch(null)
          }}
        />
        {isFinding && (
          <FindBar
            source={agent.source}
            id={id}
            onMatch={(message) => {
              setMatch(message)
              if (message) show(message)
            }}
            onClose={() => {
              setIsFinding(false)
              setMatch(null)
              input.current?.focus()
            }}
          />
        )}
        <div
          ref={area}
          className="relative flex min-h-0 flex-1 flex-col overflow-hidden"
        >
          {messages.length === 0 ? (
            <Beginning
              suggestions={state.suggestions}
              onChoose={(text) => {
                change({ ...draft, text })
                input.current?.focus()
              }}
            />
          ) : (
            <Thread ref={thread} keys={keys} isBusy={isStreaming}>
              {(key, index) => {
                const message = messages[index]
                return (
                  message && (
                    <MessageView
                      id={id}
                      message={message}
                      now={now}
                      canChange={canChange}
                      isMatch={key === match}
                    />
                  )
                )
              }}
            </Thread>
          )}
          {waiting && (
            <WaitingPlace
              key={waiting.value.id}
              ref={card}
              waiting={waiting}
              choosePlace={() =>
                placeAwayFrom(area.current && pointerIn(area.current))
              }
            />
          )}
        </div>
        <Composer
          id={id}
          state={state}
          draft={draft}
          onDraftChange={change}
          problem={problem}
          onProblemChange={onProblemChange}
          onSent={() => thread.current?.scrollToEnd()}
          onSettings={frame.onSettings}
          inputRef={input}
        />
        <Announcements conversation={conversation} waiting={waiting} />
      </div>
      {frame.hasOverview && (
        <div className="w-72 shrink-0 border-l">
          <RunOverview messages={messages} onShow={show} />
        </div>
      )}
    </div>
  )
}

function Header({
  conversation,
  frame,
  isFinding,
  onFindChange,
}: {
  conversation: Conversation
  frame: ConversationFrame
  isFinding: boolean
  onFindChange: (isOn: boolean) => void
}) {
  const title = conversation.state.title.untrusted_content
  return (
    <header className="flex h-9 shrink-0 items-center gap-1 border-b px-2">
      {frame.onShowHistory && (
        <ActionButton
          label={a("history.open")}
          variant="ghost"
          size="icon-sm"
          onClick={frame.onShowHistory}
        >
          <ListIcon />
        </ActionButton>
      )}
      <h2 className="min-w-0 flex-1 truncate px-1 text-xs/5 font-medium">
        {title === "" ? a("chat.untitled") : <Prose text={title} />}
      </h2>
      <ActionButton
        label={a("chat.find")}
        variant="ghost"
        size="icon-sm"
        aria-pressed={isFinding}
        onClick={() => onFindChange(!isFinding)}
      >
        <MagnifyingGlassIcon />
      </ActionButton>
      {frame.onShowHistory && (
        <ActionButton
          label={a("chat.new")}
          variant="ghost"
          size="icon-sm"
          onClick={frame.onNew}
        >
          <PlusIcon />
        </ActionButton>
      )}
      {frame.onOpenFull && (
        <ActionButton
          label={a("chat.openFull")}
          variant="ghost"
          size="icon-sm"
          onClick={frame.onOpenFull}
        >
          <ArrowsOutSimpleIcon />
        </ActionButton>
      )}
      <ConversationMenu
        id={conversation.id}
        title={inert(title)}
        messages={conversation.messages.length}
      />
    </header>
  )
}

function Beginning({
  suggestions,
  onChoose,
}: {
  suggestions: readonly string[]
  onChoose: (text: string) => void
}) {
  return (
    <div className="flex min-h-0 flex-1 flex-col justify-end-safe gap-4 overflow-y-auto pt-6">
      <div className="flex flex-col gap-1 px-3 text-xs/5">
        <p className="text-sm font-medium">{a("empty.title")}</p>
        <p className="text-muted-foreground">{a("empty.text")}</p>
      </div>
      {suggestions.length > 0 && (
        <Suggestions
          label={a("empty.suggestions")}
          suggestions={suggestions}
          onChoose={onChoose}
        />
      )}
    </div>
  )
}

const ENDINGS = {
  streaming: "chat.answering",
  complete: "chat.answered",
  stopped: "chat.answerStopped",
  failed: "chat.answerFailed",
  refused: "message.refused",
} as const

/**
 * Tells a screen reader what changed. The answer itself is not read out while it is written, because
 * nobody could follow it.
 */
function Announcements({
  conversation,
  waiting,
}: {
  conversation: Conversation
  waiting: Waiting | null
}) {
  const last = conversation.messages.at(-1)
  return (
    <div className="sr-only">
      <p role="status">
        {last?.author === "agent" && a(ENDINGS[last.state.kind])}
      </p>
      <p role="alert">
        {waiting?.kind === "confirmation" &&
          a("ask.announce", { sentence: waiting.value.sentence })}
        {waiting?.kind === "question" && (
          <>
            {a("question.announce")}{" "}
            <Prose text={waiting.value.text.untrusted_content} />
          </>
        )}
      </p>
    </div>
  )
}
