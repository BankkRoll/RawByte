import * as React from "react"
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  WarningIcon,
} from "@phosphor-icons/react"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { shownHost } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { c } from "@/messages/capture"
import { Method } from "@/traffic/cells"
import { formatCount } from "@/traffic/formats"

import type { ItemOutput } from "./source"
import { type CaptureStore, type CaptureView, isChanged } from "./store"

/** Time before the browser gives up at which the row warns, in milliseconds. */
const WARNS_BEFORE = 15_000

/** Reads the clock once a second. */
function useNow(): number {
  const [now, setNow] = React.useState(() => Date.now())
  React.useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1_000)
    return () => clearInterval(timer)
  }, [])
  return now
}

/** Writes whole seconds, and minutes when seconds no longer matter. */
function inSeconds(milliseconds: number): string {
  const seconds = Math.max(0, Math.round(milliseconds / 1_000))
  return seconds < 120 ? `${seconds} s` : `${Math.floor(seconds / 60)} min`
}

/** Lists what waits, oldest first. The arrow keys move through it. */
export function WaitingQueue({
  store,
  view,
  onOpen,
}: {
  store: CaptureStore
  view: CaptureView
  /** Runs when somebody opens an item with Enter or a click. */
  onOpen: () => void
}) {
  const { items, active, waiting, drafts } = view
  const id = React.useId()
  const now = useNow()
  const optionId = (item: number) => `${id}-${item}`

  React.useEffect(() => {
    if (active === null) return
    document
      .getElementById(`${id}-${active}`)
      ?.scrollIntoView({ block: "nearest" })
  }, [active, id])

  const move = (event: React.KeyboardEvent) => {
    const place = items.findIndex(({ item }) => item === active)
    const last = items.length - 1
    const next = {
      ArrowDown: Math.min(place + 1, last),
      ArrowUp: Math.max(place - 1, 0),
      Home: 0,
      End: last,
    }[event.key]
    if (event.key === "Enter") onOpen()
    const item = next === undefined ? undefined : items[next]
    if (!item) return
    event.preventDefault()
    store.choose(item.item)
  }

  return (
    <div className="flex size-full min-h-0 flex-col">
      <ul
        role="listbox"
        tabIndex={0}
        aria-label={c("queue.label")}
        aria-activedescendant={active === null ? undefined : optionId(active)}
        className="min-h-0 flex-1 overflow-y-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onKeyDown={move}
      >
        {items.map((item) => {
          const draft = drafts.get(item.item)
          return (
            <QueueRow
              key={item.item}
              id={optionId(item.item)}
              item={item}
              now={now}
              isActive={item.item === active}
              isChanged={draft !== undefined && isChanged(draft)}
              onChoose={() => {
                store.choose(item.item)
                onOpen()
              }}
            />
          )
        })}
      </ul>
      {waiting > items.length && (
        <p
          role="status"
          className="shrink-0 border-t bg-card px-2 py-1 text-2xs/4 text-muted-foreground"
        >
          {c("queue.more", { count: formatCount(waiting - items.length) })}
        </p>
      )}
    </div>
  )
}

function QueueRow({
  id,
  item,
  now,
  isActive,
  isChanged,
  onChoose,
}: {
  id: string
  item: ItemOutput
  now: number
  isActive: boolean
  isChanged: boolean
  onChoose: () => void
}) {
  const { kind, traffic, since, client_leaves } = item
  const { method, host, path, status } = traffic.untrusted_content
  const isToBrowser = kind === "response" || kind === "message_to_browser"
  const Direction = isToBrowser ? ArrowLeftIcon : ArrowRightIcon
  const left = client_leaves - now
  return (
    <li
      id={id}
      role="option"
      aria-selected={isActive}
      className={cn(
        "relative flex cursor-default flex-col gap-0.5 border-b px-2 py-1.5 text-xs",
        isActive
          ? "bg-accent text-accent-foreground before:absolute before:inset-y-0 before:left-0 before:w-0.5 before:bg-link"
          : "hover:bg-accent/50"
      )}
      onClick={onChoose}
    >
      <span className="flex min-w-0 items-center gap-2">
        <Direction aria-hidden="true" className="size-3 shrink-0" />
        <span className="shrink-0 text-2xs text-muted-foreground">
          {c(`kind.${kind}`)}
        </span>
        {isChanged && (
          <span className="shrink-0 border border-warning px-1 text-2xs text-warning">
            {c("queue.changed")}
          </span>
        )}
        <span className="ml-auto shrink-0 text-2xs text-muted-foreground tabular-nums">
          {inSeconds(now - since)}
        </span>
      </span>
      <span className="flex min-w-0 items-center gap-2">
        {method !== null && (
          <span className="shrink-0">
            <Method method={method} />
          </span>
        )}
        {status !== null && <UntrustedText text={status} limit={40} />}
        <span className="min-w-0 truncate">
          <UntrustedText
            text={`${shownHost(host).text}${path ?? ""}`}
            hasTitle
          />
        </span>
      </span>
      {left < WARNS_BEFORE && (
        <span className="flex items-center gap-1.5 text-2xs text-warning">
          <WarningIcon aria-hidden="true" className="size-3 shrink-0" />
          {left > 0
            ? c("queue.leaves", {
                time: inSeconds(left),
              })
            : c("queue.left")}
        </span>
      )}
    </li>
  )
}
