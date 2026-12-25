import * as React from "react"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { cn } from "cn"
import { toast } from "sonner"

import { a } from "@/messages/agent"

import type { AgentState } from "./agent-context"
import { type Chat, ChatContext, reasonOf } from "./chat-context"
import type { WaitingItem } from "./source"
import { WaitingDock } from "./waiting-dock"

/**
 * Lists what waits outside of the open conversation: in another one, or in none, as when an outside
 * tool asks by itself. Each can be answered here, inline.
 */
export function WaitingList({ agent }: { agent: AgentState }) {
  const { source, announcer, openId, open } = agent
  const [chosen, setChosen] = React.useState<string | null>(null)
  const items = agent.waitingItems.filter(
    ({ conversation }) => conversation?.id !== openId
  )
  const chat = React.useMemo<Chat>(
    () => ({
      source,
      attempt: (call) => {
        call.catch((error: unknown) =>
          toast.error(a("chat.failed", { reason: reasonOf(error) }))
        )
      },
      // Links work in the conversation itself.
      askAddress: () => undefined,
      openEvidence: (link) => source.openEvidence(link),
      say: (text) => announcer.say(text),
    }),
    [source, announcer]
  )
  const shown = items.find(({ asks }) => asks.value.id === chosen)
  const section = React.useRef<HTMLElement>(null)
  const card = React.useRef<HTMLDivElement>(null)
  const shownId = shown?.asks.value.id ?? null
  React.useEffect(() => {
    if (shownId === null) return
    const place = section.current
    card.current?.focus()
    return () => {
      requestAnimationFrame(() => {
        // The focus was on a question that is gone now.
        if (document.activeElement === document.body) place?.focus()
      })
    }
  }, [shownId])
  if (items.length === 0) return null
  return (
    <ChatContext value={chat}>
      <section
        ref={section}
        tabIndex={-1}
        aria-label={a("waiting.title")}
        className="flex max-h-4/5 shrink-0 flex-col overflow-y-auto border-b bg-sidebar text-xs/5 outline-none"
      >
        <h2 className="shrink-0 px-3 pt-2 pb-1 font-medium">
          {a("waiting.title")}{" "}
          <span className="text-warning tabular-nums">{items.length}</span>
        </h2>
        <ul
          className={cn(
            "divide-y overflow-y-auto border-t",
            shown ? "max-h-28 shrink-0" : "min-h-0"
          )}
        >
          {items.map((item) => (
            <Row
              key={item.asks.value.id}
              item={item}
              isChosen={item.asks.value.id === chosen}
              onChosenChange={(isChosen) =>
                setChosen(isChosen ? item.asks.value.id : null)
              }
              onOpen={open}
            />
          ))}
        </ul>
        {shown && (
          <WaitingDock
            key={shownId}
            ref={card}
            waiting={{ ...shown.asks, count: 1 }}
          />
        )}
      </section>
    </ChatContext>
  )
}

function Row({
  item: { asks, conversation },
  isChosen,
  onChosenChange,
  onOpen,
}: {
  item: WaitingItem
  isChosen: boolean
  onChosenChange: (isChosen: boolean) => void
  onOpen: AgentState["open"]
}) {
  const id = React.useId()
  const text =
    asks.kind === "approval"
      ? asks.value.sentence
      : asks.value.text.untrusted_content
  const title = conversation?.title.untrusted_content
  return (
    <li>
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 px-3 py-1.5">
        <span className="min-w-40 flex-1 wrap-anywhere">
          <span id={`${id}-text`} className="line-clamp-2">
            <UntrustedText text={text} />
          </span>
          <span className="line-clamp-1 text-2xs text-muted-foreground">
            {title === undefined ? (
              a("waiting.noConversation")
            ) : title === "" ? (
              a("chat.untitled")
            ) : (
              <Prose text={title} />
            )}
          </span>
        </span>
        <Button
          variant="outline"
          size="sm"
          aria-expanded={isChosen}
          aria-describedby={`${id}-text`}
          onClick={() => onChosenChange(!isChosen)}
        >
          {a(isChosen ? "waiting.hide" : "waiting.answer")}
        </Button>
        {conversation && (
          <Button
            variant="ghost"
            size="sm"
            aria-describedby={`${id}-text`}
            onClick={() => onOpen(conversation.id)}
          >
            {a("waiting.open")}
          </Button>
        )}
      </div>
    </li>
  )
}
