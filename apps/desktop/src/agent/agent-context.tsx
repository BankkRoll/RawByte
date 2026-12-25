/** The state of the agent screens that outlives them: the open conversation and unsent messages. */
import * as React from "react"

import { useScreenActions } from "@/actions/action-context"

import type { ChatSource, ConversationId, MessageDraft } from "./source"

/** A wish to move the focus, made before the screen may even be there. */
export type FocusWish = {
  target: "input" | "waiting"
  /** Counts wishes, so that each one is granted once. */
  number: number
}

/** What the panel, the full screen and the window share. */
export type AgentState = {
  source: ChatSource
  /** Null while no conversation is open. */
  openId: ConversationId | null
  open: (id: ConversationId | null) => void
  /** Unsent messages. They survive a change of the screen, but not the end of the app. */
  drafts: Map<ConversationId, MessageDraft>
  /** Conversations that wait for a person. */
  waiting: number
  wish: FocusWish | null
  /** Takes the wish back after it was granted. */
  grant: () => void
}

const AgentContext = React.createContext<AgentState | null>(null)

/** Reads the shared state, or null while no engine provides conversations. */
export function useAgent(): AgentState | null {
  return React.useContext(AgentContext)
}

/**
 * Holds the state for one source.
 *
 * @param props.onShow Brings an agent screen into view.
 */
export function AgentProvider({
  source,
  onShow,
  children,
}: {
  source: ChatSource | null
  onShow: () => void
  children: React.ReactNode
}) {
  return source === null ? (
    children
  ) : (
    <ConnectedAgent source={source} onShow={onShow}>
      {children}
    </ConnectedAgent>
  )
}

function ConnectedAgent({
  source,
  onShow,
  children,
}: {
  source: ChatSource
  onShow: () => void
  children: React.ReactNode
}) {
  // Undefined until the history says which conversation was the last one.
  const [chosen, setChosen] = React.useState<ConversationId | null>()
  const [waiting, setWaiting] = React.useState<readonly ConversationId[]>([])
  const [wish, setWish] = React.useState<FocusWish | null>(null)
  const [drafts] = React.useState(() => new Map<ConversationId, MessageDraft>())

  React.useEffect(() => {
    let isCurrent = true
    const read = () => {
      source.conversations({ text: "", cursor: null }).then(
        ({ conversations }) => {
          if (!isCurrent) return
          setChosen((old) =>
            old === undefined ? (conversations[0]?.id ?? null) : old
          )
          setWaiting(
            conversations
              .filter(({ activity }) => activity === "waiting")
              .map(({ id }) => id)
          )
        },
        // The history shows the reason. Here it only means that nothing is known to wait.
        () => {
          if (isCurrent) setWaiting([])
        }
      )
    }
    read()
    const end = source.watchConversations(read)
    return () => {
      isCurrent = false
      end()
    }
  }, [source])

  const show = (target: FocusWish["target"]) => {
    setWish((old) => ({ target, number: (old?.number ?? 0) + 1 }))
    onShow()
  }
  useScreenActions({
    "agent.ask": { run: () => show("input") },
    "agent.review": {
      run: () => {
        const [first] = waiting
        if (first && (!chosen || !waiting.includes(chosen))) setChosen(first)
        show("waiting")
      },
    },
  })

  const grant = React.useCallback(() => setWish(null), [])
  const state = React.useMemo<AgentState>(
    () => ({
      source,
      openId: chosen ?? null,
      open: setChosen,
      drafts,
      waiting: waiting.length,
      wish,
      grant,
    }),
    [source, chosen, drafts, waiting, wish, grant]
  )
  return <AgentContext value={state}>{children}</AgentContext>
}
