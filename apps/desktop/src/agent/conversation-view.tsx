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

import { type AgentState, EMPTY_DRAFT } from "./agent-context"
import { AddressQuestion } from "./address-question"
import type { Announcer } from "./announcements"
import { type Chat, ChatContext, reasonOf, useChat } from "./chat-context"
import { attachmentKey } from "./attachment-key"
import { Composer } from "./composer"
import { ConversationMenu } from "./conversation-menu"
import { ConversationStore } from "./conversation-store"
import { FindBar } from "./find-bar"
import { MessageView } from "./message-view"
import { noticeOf } from "./obstacle"
import type { OpenSettings } from "./open-settings"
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
import { WaitingDock } from "./waiting-dock"
import { WaitingPlace } from "./waiting-place"

/** What the surroundings of a conversation decide. */
export type ConversationFrame = {
  /** Shows the history, or undefined while it is beside the conversation. */
  onShowHistory: (() => void) | undefined
  /** Opens the conversation in the center, or undefined when it is there. */
  onOpenFull: (() => void) | undefined
  hasOverview: boolean
  onNew: () => void
  onSettings: OpenSettings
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
  const { source, announcer } = agent
  const store = React.useMemo(
    () => new ConversationStore(source, id),
    [source, id]
  )
  const conversation = React.useSyncExternalStore(store.subscribe, store.get)
  const closed = React.useSyncExternalStore(store.subscribe, store.getClosed)
  const [problem, setProblem] = React.useState<string | null>(null)
  const [address, setAddress] = React.useState<string | null>(null)
  const link = React.useRef<Element | null>(null)

  const chat = React.useMemo<Chat>(
    () => ({
      source,
      attempt: (call) => {
        call.catch((error: unknown) => setProblem(reasonOf(error)))
      },
      askAddress: (next) => {
        link.current = document.activeElement
        setAddress(next)
      },
      openEvidence: (link) => source.openEvidence(link),
      say: (text) => announcer.say(text),
    }),
    [source, announcer]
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
        problem={problem}
        onProblemChange={setProblem}
        address={address}
        onAddressClose={() => {
          setAddress(null)
          if (link.current instanceof HTMLElement) link.current.focus()
        }}
      />
    </ChatContext>
  )
}

function OpenConversation({
  agent,
  conversation,
  frame,
  problem,
  onProblemChange,
  address,
  onAddressClose,
}: {
  agent: AgentState
  conversation: Conversation
  frame: ConversationFrame
  problem: string | null
  onProblemChange: (problem: string | null) => void
  /** Where a link goes that was just used, while the person has not said whether to open it. */
  address: string | null
  onAddressClose: () => void
}) {
  const { attempt } = useChat()
  const { id, state, messages } = conversation
  const now = useNow()
  const thread = React.useRef<ThreadHandle>(null)
  const area = React.useRef<HTMLDivElement>(null)
  const card = React.useRef<HTMLDivElement>(null)
  const input = React.useRef<HTMLTextAreaElement>(null)
  const screen = React.useId()
  const { drafts, enterScreen, leaveScreen } = agent
  const draft = React.useSyncExternalStore(
    drafts.subscribe,
    () => drafts.get(id) ?? EMPTY_DRAFT
  )
  const [isPreviewing, setIsPreviewing] = React.useState(false)
  const [isFinding, setIsFinding] = React.useState(false)
  const [match, setMatch] = React.useState<MessageId | null>(null)
  const [shownId, setShownId] = React.useState<string | null>(null)

  const waiting = waitingNow(shownId, state.approvals, state.questions)
  const waitingId = waiting?.value.id ?? null
  if (waitingId !== shownId) setShownId(waitingId)

  React.useEffect(() => {
    // The focus was on a question that is gone now. The input would be the wrong place, because a
    // second press of Enter would send what is written there.
    const place = area.current
    return () => {
      if (waitingId === null) return
      requestAnimationFrame(() => {
        if (document.activeElement === document.body) place?.focus()
      })
    }
  }, [waitingId])
  React.useEffect(() => {
    enterScreen(screen)
    return () => leaveScreen(screen)
  }, [screen, enterScreen, leaveScreen])

  const { grant } = agent
  // The same conversation can be open twice, and only one of the two may take the focus.
  const wish = agent.screen === screen ? agent.wish : null
  if (wish?.target === "preview" && !isPreviewing) setIsPreviewing(true)
  React.useEffect(() => {
    if (!wish) return
    // The preview is a dialog, which takes the focus itself.
    if (wish.target !== "preview") {
      const place = wish.target === "waiting" ? card.current : null
      ;(place ?? input.current)?.focus()
    }
    grant()
  }, [wish, grant])
  useReport(agent.announcer, screen, conversation, waiting, draft)

  const change = (next: MessageDraft) => drafts.set(id, next)
  const forgetSent = (sent: MessageDraft) => {
    const { text, attachments } = drafts.get(id) ?? EMPTY_DRAFT
    const gone = new Set(sent.attachments.map(attachmentKey))
    drafts.set(id, {
      text: text === sent.text ? "" : text,
      attachments: attachments.filter((one) => !gone.has(attachmentKey(one))),
    })
    thread.current?.scrollToEnd()
  }
  const choosePlace = () =>
    placeAwayFrom(area.current && pointerIn(area.current))
  const show = (message: MessageId) => thread.current?.scrollTo(message)
  const keys = React.useMemo(() => messages.map((one) => one.id), [messages])
  const canChange = state.run.kind === "idle"
  const isStreaming = messages.at(-1)?.state.kind === "streaming"

  return (
    <div
      className="flex size-full min-h-0 min-w-0"
      onFocusCapture={() => enterScreen(screen)}
    >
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
          tabIndex={-1}
          className="relative flex min-h-0 flex-1 flex-col overflow-hidden outline-none"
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
          {address !== null && (
            <WaitingPlace key={address} choosePlace={choosePlace}>
              <AddressQuestion
                address={address}
                onOpen={() => attempt(agent.source.openAddress(address))}
                onClose={onAddressClose}
              />
            </WaitingPlace>
          )}
          {waiting && (
            <WaitingPlace
              key={waiting.value.id}
              choosePlace={choosePlace}
              isHidden={address !== null}
            >
              <WaitingDock ref={card} waiting={waiting} />
            </WaitingPlace>
          )}
        </div>
        <Composer
          id={id}
          state={state}
          draft={draft}
          onDraftChange={change}
          problem={problem}
          onProblemChange={onProblemChange}
          onSent={forgetSent}
          isPreviewing={isPreviewing}
          onPreviewChange={setIsPreviewing}
          onSettings={frame.onSettings}
          inputRef={input}
        />
      </div>
      {frame.hasOverview && (
        <div className="w-72 shrink-0 border-l">
          <RunOverview
            messages={messages}
            reviews={state.reviews}
            coverage={state.coverage}
            onShow={show}
          />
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
function useReport(
  announcer: Announcer,
  screen: string,
  { messages, state }: Conversation,
  waiting: Waiting | null,
  draft: MessageDraft
) {
  const last = messages.at(-1)
  const ending =
    last?.author === "agent" ? `${last.id} ${last.state.kind}` : null
  // What was over before the conversation was opened is no news.
  const [first] = React.useState(ending)
  const answer =
    last && ending !== null && ending !== first
      ? a(ENDINGS[last.state.kind])
      : ""
  const notice = noticeOf(state.obstacle, draft)
  const asked =
    waiting === null
      ? ""
      : waiting.kind === "approval"
        ? a("ask.announce", { sentence: waiting.value.sentence })
        : `${a("question.announce")} ${inert(waiting.value.text.untrusted_content)}`
  React.useEffect(() => {
    announcer.report(screen, { answer, notice, waiting: asked })
  }, [announcer, screen, answer, notice, asked])
  React.useEffect(
    () => () => announcer.report(screen, null),
    [announcer, screen]
  )
}
