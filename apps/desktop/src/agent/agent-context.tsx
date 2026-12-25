/** The state of the agent screens that outlives them: the open conversation and unsent messages. */
import * as React from "react"

import { useScreenActions } from "@/actions/action-context"
import { webviewStore } from "@/welcome/store"

import { Announcements, Announcer } from "./announcements"
import { attachmentKey } from "./attachment-key"
import type { PlanDraft } from "./plan-draft"
import { SharedMap } from "./shared-map"
import type {
  Attachment,
  ChatSource,
  ConversationId,
  MessageDraft,
  WaitingItem,
} from "./source"

/** A wish to move the focus, made before the screen may even be there. */
export type FocusWish = {
  target: "input" | "waiting" | "preview"
  /** Counts wishes, so that each one is granted once. */
  number: number
}

/** An unsent message without anything in it. */
export const EMPTY_DRAFT: MessageDraft = { text: "", attachments: [] }

/** Changes to a plan that are not approved yet. */
export type KeptPlanDraft = {
  /** The content that was changed, as `contentOf` names it. */
  content: string
  draft: PlanDraft
  /** Each change in words, for the case that another plan arrives. */
  words: readonly string[]
  /** Changes to an earlier plan, which are not part of this one. */
  lost: readonly string[]
}

/** What the panel, the full screen and the window share. */
export type AgentState = {
  source: ChatSource
  /** Null while no conversation is open. */
  openId: ConversationId | null
  open: (id: ConversationId | null) => void
  /** Unsent messages. They survive a change of the screen, but not the end of the app. */
  drafts: SharedMap<ConversationId, MessageDraft>
  planDrafts: SharedMap<ConversationId, KeptPlanDraft>
  announcer: Announcer
  /**
   * Adds things to the unsent message of the open conversation and shows what would leave the
   * computer. It sends nothing. Rejects when no conversation could be started.
   */
  askAbout: (attachments: readonly Attachment[]) => Promise<void>
  /** Everything that waits for the person, in any conversation or in none. */
  waitingItems: readonly WaitingItem[]
  wish: FocusWish | null
  /** Takes the wish back after it was granted. */
  grant: () => void
  /** The screen that grants wishes: the one that was used or opened last. */
  screen: string | null
  /** Puts a screen first. */
  enterScreen: (screen: string) => void
  leaveScreen: (screen: string) => void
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
  const [waiting, setWaiting] = React.useState<readonly WaitingItem[]>([])
  const [wish, setWish] = React.useState<FocusWish | null>(null)
  const [screens, setScreens] = React.useState<readonly string[]>([])
  const [shared] = React.useState(() => ({
    drafts: new SharedMap<ConversationId, MessageDraft>(),
    planDrafts: new SharedMap<ConversationId, KeptPlanDraft>(),
    announcer: new Announcer(),
    enterScreen: (screen: string) =>
      setScreens((old) =>
        old.at(-1) === screen
          ? old
          : [...old.filter((other) => other !== screen), screen]
      ),
    leaveScreen: (screen: string) =>
      setScreens((old) => old.filter((other) => other !== screen)),
  }))

  React.useEffect(() => {
    let isCurrent = true
    const read = () => {
      source.conversations({ text: "", cursor: null }).then(
        ({ conversations }) => {
          if (!isCurrent) return
          setChosen((old) =>
            old === undefined ? (conversations[0]?.id ?? null) : old
          )
        },
        // The history shows the reason.
        () => undefined
      )
      source.waiting().then(
        (items) => {
          if (isCurrent) setWaiting(items)
        },
        // The last answer stays. An entry that is gone says so when somebody opens it.
        () => undefined
      )
    }
    read()
    const end = source.watchConversations(read)
    return () => {
      isCurrent = false
      end()
    }
  }, [source])

  const show = React.useCallback(
    (target: FocusWish["target"]) => {
      setWish((old) => ({ target, number: (old?.number ?? 0) + 1 }))
      onShow()
    },
    [onShow]
  )
  useScreenActions({
    "agent.ask": { run: () => show("input") },
    "agent.review": {
      run: () => {
        const places = waiting.map(({ conversation }) => conversation?.id)
        const first = places.find((id) => id !== undefined)
        if (first && (!chosen || !places.includes(chosen))) setChosen(first)
        show("waiting")
      },
    },
  })

  const askAbout = React.useCallback(
    async (attachments: readonly Attachment[]) => {
      const { drafts } = shared
      const id =
        chosen ?? (await source.create(webviewStore.load().answers.mode))
      const draft = drafts.get(id) ?? EMPTY_DRAFT
      const known = new Set(draft.attachments.map(attachmentKey))
      drafts.set(id, {
        ...draft,
        attachments: [
          ...draft.attachments,
          ...attachments.filter((one) => !known.has(attachmentKey(one))),
        ],
      })
      setChosen(id)
      show("preview")
    },
    [source, chosen, shared, show]
  )

  const grant = React.useCallback(() => setWish(null), [])
  const screen = screens.at(-1) ?? null
  const state = React.useMemo<AgentState>(
    () => ({
      ...shared,
      askAbout,
      source,
      openId: chosen ?? null,
      open: setChosen,
      waitingItems: waiting,
      wish,
      grant,
      screen,
    }),
    [source, chosen, shared, askAbout, waiting, wish, grant, screen]
  )
  return (
    <AgentContext value={state}>
      {children}
      <Announcements announcer={shared.announcer} />
    </AgentContext>
  )
}
