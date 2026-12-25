import * as React from "react"
import { CaretDownIcon, CaretUpIcon, XIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"

import { a } from "@/messages/agent"

import { reasonOf } from "./chat-context"
import type { ChatSource, ConversationId, MessageId } from "./source"
import { useDebounced } from "./use-debounced"

type Matches = { ids: readonly MessageId[]; index: number }

/**
 * Looks for text in the whole conversation, also in messages that are not drawn.
 *
 * @param props.onMatch Hears which message to show, or null when there is none.
 */
export function FindBar({
  source,
  id,
  onMatch,
  onClose,
}: {
  source: ChatSource
  id: ConversationId
  onMatch: (message: MessageId | null) => void
  onClose: () => void
}) {
  const [text, setText] = React.useState("")
  const [matches, setMatches] = React.useState<Matches | null>(null)
  const [problem, setProblem] = React.useState<string | null>(null)
  const wanted = useDebounced(text.trim())

  const show = React.useEffectEvent((next: Matches | null) => {
    setMatches(next)
    onMatch(next?.ids[next.index] ?? null)
  })
  React.useEffect(() => {
    let isCurrent = true
    const search =
      wanted === "" ? Promise.resolve(null) : source.find(id, wanted)
    search.then(
      (ids) => {
        if (!isCurrent) return
        setProblem(null)
        // The newest match is the closest one to what is on screen.
        show(ids && { ids, index: Math.max(ids.length - 1, 0) })
      },
      (error: unknown) => {
        if (isCurrent) setProblem(reasonOf(error))
      }
    )
    return () => {
      isCurrent = false
    }
  }, [source, id, wanted])

  const step = (by: 1 | -1) => {
    if (!matches || matches.ids.length === 0) return
    const { ids, index } = matches
    const next = { ids, index: (index + by + ids.length) % ids.length }
    setMatches(next)
    onMatch(ids[next.index] ?? null)
  }
  const hasMatches = matches !== null && matches.ids.length > 0

  return (
    <div
      role="search"
      className="flex shrink-0 items-center gap-1 border-b px-2 py-1"
    >
      <Input
        autoFocus
        aria-label={a("chat.find")}
        placeholder={a("chat.find")}
        value={text}
        className="h-6 min-w-0 flex-1"
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onClose()
          if (event.key === "Enter") step(event.shiftKey ? 1 : -1)
        }}
      />
      <span
        role="status"
        className="shrink-0 text-2xs text-muted-foreground tabular-nums"
      >
        {problem !== null
          ? a("chat.failed", { reason: problem })
          : matches &&
            (hasMatches
              ? a("chat.findCount", {
                  index: matches.index + 1,
                  count: matches.ids.length,
                })
              : a("chat.findNone"))}
      </span>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={a("chat.findPrevious")}
        disabled={!hasMatches}
        onClick={() => step(-1)}
      >
        <CaretUpIcon />
      </Button>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={a("chat.findNext")}
        disabled={!hasMatches}
        onClick={() => step(1)}
      >
        <CaretDownIcon />
      </Button>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={a("chat.findClose")}
        onClick={onClose}
      >
        <XIcon />
      </Button>
    </div>
  )
}
