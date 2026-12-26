import * as React from "react"
import { ArrowLeftIcon, ArrowRightIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { c } from "@/messages/capture"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"

import { formatSize, formatTime } from "../formats"
import type { ExchangeId, StreamPage, TrafficSource } from "../source"
import { useLoaded } from "../use-loaded"

/** Size of the part that the engine returns of one message. */
const SHOWN_BYTES = 4_096

type Pages = { messages: StreamPage["messages"]; more: boolean }

/**
 * Lists the messages of a WebSocket in the order in which they were seen.
 *
 * @param props.revision Changes when something in the traffic changed, and new messages are read.
 */
export function MessagesView({
  source,
  id,
  revision,
}: {
  source: TrafficSource
  id: ExchangeId
  revision: number
}) {
  const [pages, setPages] = React.useState<Pages | null>(null)
  const [wanted, setWanted] = React.useState(1)
  const last = pages?.messages.at(-1)?.position ?? 0
  const isFull = pages?.more === true && wanted <= 0
  const { value, error, isLoading, retry } = useLoaded(
    isFull ? null : `${id} ${wanted} ${revision}`,
    async (signal) => {
      const page = await source.messages(id, last, signal)
      setPages((old) => {
        const known = old?.messages ?? []
        const newest = known.at(-1)?.position ?? 0
        return {
          messages: [
            ...known,
            ...page.messages.filter(({ position }) => position > newest),
          ],
          more: page.more,
        }
      })
      // The next page waits until somebody asks for it.
      if (page.more) setWanted(0)
      return page
    }
  )
  if (error !== null && !pages) {
    return (
      <ErrorState
        title={c("messages.failed")}
        reason={error}
        code="traffic.messages"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!pages) return <LoadingState name={c("messages.loading")} />
  if (pages.messages.length === 0) {
    return (
      <EmptyState title={c("messages.tab")} description={c("messages.none")} />
    )
  }
  return (
    <div
      role="region"
      aria-label={c("messages.label")}
      tabIndex={0}
      className="size-full overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
    >
      <ol className="text-xs/5">
        {pages.messages.map((message) => (
          <Message key={message.position} message={message} />
        ))}
      </ol>
      <div className="flex min-h-9 items-center gap-2 px-2 text-2xs text-muted-foreground">
        {isLoading && <Spinner aria-hidden="true" className="size-3" />}
        {pages.more ? (
          <Button
            variant="outline"
            size="sm"
            onClick={() => setWanted(last + 1)}
          >
            {c("messages.more")}
          </Button>
        ) : (
          value && (
            <span role="status">
              {c(value.is_closed ? "messages.closed" : "messages.open")}
            </span>
          )
        )}
        {error !== null && (
          <span role="alert" className="text-destructive">
            {c("messages.failed")}{" "}
            <Button variant="outline" size="sm" onClick={retry}>
              {c("tryAgain")}
            </Button>
          </span>
        )}
      </div>
    </div>
  )
}

const Message = React.memo(function Message({
  message,
}: {
  message: StreamPage["messages"][number]
}) {
  const { direction, time, size, is_cut, completeness, traffic } = message
  const { kind, content } = traffic.untrusted_content
  const Direction = direction === "sent" ? ArrowRightIcon : ArrowLeftIcon
  return (
    <li className="border-b px-2 py-1">
      <p className="flex flex-wrap items-center gap-x-3 text-2xs text-muted-foreground">
        <span className="flex items-center gap-1.5">
          <Direction aria-hidden="true" className="size-3" />
          {c(`messages.${direction}`)}
        </span>
        <span className="tabular-nums">{formatTime(time)}</span>
        <UntrustedText text={kind} limit={40} />
        <span className="tabular-nums">{formatSize(size)}</span>
        {content.encoding === "base64" && <span>{c("messages.binary")}</span>}
        {is_cut && (
          <span>{c("messages.cut", { size: formatSize(SHOWN_BYTES) })}</span>
        )}
        {completeness !== "complete" && (
          <span className="text-warning">{c("messages.partly")}</span>
        )}
      </p>
      <p className="wrap-anywhere whitespace-pre-wrap">
        <UntrustedText text={content.text} limit={8_192} />
      </p>
    </li>
  )
})
