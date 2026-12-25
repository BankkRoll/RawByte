import * as React from "react"
import { GitBranchIcon, PlusIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { a } from "@/messages/agent"

import type { AgentState } from "./agent-context"
import { ConversationMenu } from "./conversation-menu"
import { type Age, ageOf, moment } from "./format"
import type { ConversationId, ConversationSummary } from "./source"
import { useDebounced } from "./use-debounced"
import { useLoaded } from "./use-loaded"
import { useNow } from "./use-now"

const AGES: readonly Age[] = ["today", "yesterday", "week", "older"]

/** Every conversation of the project, by age, with a search. */
export function History({
  agent,
  onNew,
  onOpen,
}: {
  agent: AgentState
  onNew: () => void
  onOpen: (id: ConversationId) => void
}) {
  const { source, openId } = agent
  const now = useNow()
  const [text, setText] = React.useState("")
  const [pages, setPages] = React.useState(1)
  const wanted = useDebounced(text.trim())

  const read = React.useCallback(async () => {
    const found: ConversationSummary[] = []
    let cursor: string | null = null
    for (let page = 0; page < pages; page += 1) {
      const answer = await source.conversations({ text: wanted, cursor })
      found.push(...answer.conversations)
      cursor = answer.next
      if (cursor === null) break
    }
    return { found, hasMore: cursor !== null }
  }, [source, wanted, pages])
  const [loaded, again] = useLoaded(read)
  React.useEffect(() => source.watchConversations(again), [source, again])

  return (
    <nav
      aria-label={a("history.title")}
      className="flex size-full min-h-0 min-w-0 flex-col bg-sidebar"
    >
      <div className="flex shrink-0 items-center gap-1 border-b p-2">
        <Input
          type="search"
          aria-label={a("history.search")}
          placeholder={a("history.search")}
          value={text}
          className="min-w-0 flex-1"
          onChange={(event) => {
            setText(event.target.value)
            setPages(1)
          }}
        />
        <ActionButton
          label={a("chat.new")}
          variant="outline"
          size="icon"
          onClick={onNew}
        >
          <PlusIcon />
        </ActionButton>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-2">
        {loaded.state === "failed" && (
          <p role="alert" className="p-3 text-xs/5 text-destructive">
            {a("history.failed", { reason: loaded.reason })}
          </p>
        )}
        {loaded.state === "ready" && loaded.value.found.length === 0 && (
          <p className="p-3 text-xs/5 wrap-anywhere text-muted-foreground">
            {wanted === ""
              ? a("history.empty")
              : a("history.noMatch", { text: wanted })}
          </p>
        )}
        {loaded.state === "ready" &&
          AGES.map((age) => {
            const rows = loaded.value.found.filter(
              ({ updated }) => ageOf(updated, now) === age
            )
            return (
              rows.length > 0 && (
                <section key={age} aria-label={a(`history.${age}`)}>
                  <h2 className="px-3 pt-3 pb-1 text-2xs text-muted-foreground">
                    {a(`history.${age}`)}
                  </h2>
                  <ul>
                    {rows.map((row) => (
                      <HistoryRow
                        key={row.id}
                        row={row}
                        now={now}
                        isOpen={row.id === openId}
                        onOpen={() => onOpen(row.id)}
                      />
                    ))}
                  </ul>
                </section>
              )
            )
          })}
        {loaded.state === "ready" && loaded.value.hasMore && (
          <div className="p-2">
            <Button
              variant="outline"
              size="sm"
              className="w-full"
              onClick={() => setPages((old) => old + 1)}
            >
              {a("history.more")}
            </Button>
          </div>
        )}
      </div>
    </nav>
  )
}

function HistoryRow({
  row,
  now,
  isOpen,
  onOpen,
}: {
  row: ConversationSummary
  now: number
  isOpen: boolean
  onOpen: () => void
}) {
  const title = row.title.untrusted_content
  return (
    <li
      data-open={isOpen || undefined}
      className="relative flex min-w-0 items-center pr-1 before:absolute before:inset-y-0 before:left-0 before:w-0.5 hover:bg-muted data-open:bg-muted data-open:before:bg-link"
    >
      <button
        type="button"
        aria-current={isOpen || undefined}
        className="flex min-w-0 flex-1 cursor-pointer flex-col px-3 py-1.5 text-left text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onClick={onOpen}
      >
        <span className="w-full truncate">
          {title === "" ? a("chat.untitled") : <Prose text={title} />}
        </span>
        <span className="flex w-full min-w-0 items-center gap-2 text-2xs text-muted-foreground tabular-nums">
          {row.parent !== null && (
            <>
              <GitBranchIcon aria-hidden="true" className="size-3 shrink-0" />
              <span className="sr-only">{a("history.branched")}</span>
            </>
          )}
          <span className="shrink-0">{moment(row.updated, now)}</span>
          <span className="truncate">
            {a("history.count", { count: row.messages })}
          </span>
          {row.activity !== "idle" && (
            <span
              className={
                row.activity === "waiting"
                  ? "ml-auto shrink-0 text-warning"
                  : "ml-auto shrink-0 text-info"
              }
            >
              {a(`history.${row.activity}`)}
            </span>
          )}
        </span>
      </button>
      <ConversationMenu
        id={row.id}
        title={inert(title)}
        messages={row.messages}
      />
    </li>
  )
}
