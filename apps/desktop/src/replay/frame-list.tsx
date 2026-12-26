import * as React from "react"
import { ArrowDownLeftIcon, ArrowUpRightIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { MessageViewer } from "@rawbyte/ui/components/message-viewer"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { isText } from "@/decoder/readable"
import { r } from "@/messages/replay"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { copyBytes } from "@/traffic/clipboard"
import { textOf } from "@/traffic/format/bytes"
import { formatDuration, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"
import type { ExchangeId } from "@/traffic/source"
import { useLoaded } from "@/traffic/use-loaded"

import type { Frame, ReplaySource } from "./source"

const ROW_HEIGHT = 28
/** Start of a payload that a row shows, in bytes. */
const SHOWN = 200

/** The messages of a conversation in order, and the chosen one in full. */
export function FrameList({
  source,
  exchange,
}: {
  source: ReplaySource
  exchange: ExchangeId
}) {
  const [frames, setFrames] = React.useState<readonly Frame[]>([])
  const [cursor, setCursor] = React.useState<string | null>(null)
  const [chosen, setChosen] = React.useState(0)
  const page = useLoaded(`${exchange} ${cursor ?? ""}`, async (signal) => {
    const { frames: more, next_cursor } = await source.frames(
      exchange,
      cursor,
      signal
    )
    setFrames((old) => [
      ...old.filter(({ number }) => number < (more[0]?.number ?? Infinity)),
      ...more,
    ])
    return next_cursor
  })
  const id = React.useId()
  const [ref, list] = useVirtualRows({
    count: frames.length,
    rowHeight: ROW_HEIGHT,
  })
  const frame = frames[chosen]

  if (frames.length === 0) {
    if (page.error !== null) {
      return (
        <ErrorState
          title={r("frames.failed")}
          reason={inert(page.error)}
          code="replay.frames"
          isDataSafe
          onRetry={page.retry}
        />
      )
    }
    if (page.isLoading) return <LoadingState name={r("frames.loading")} />
    return <EmptyState description={r("frames.none")} />
  }
  const goTo = (place: number) => {
    const next = Math.min(frames.length - 1, Math.max(0, place))
    setChosen(next)
    list.scrollTo(next)
  }
  const next = page.value ?? null
  return (
    <div className="flex size-full min-h-0 flex-col">
      <div
        ref={ref}
        role="listbox"
        tabIndex={0}
        aria-label={r("frames.list")}
        aria-activedescendant={`${id}-${chosen}`}
        className="group/list relative min-h-0 flex-1 overflow-y-auto overscroll-contain outline-none"
        onScroll={list.onScroll}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") goTo(chosen + 1)
          else if (event.key === "ArrowUp") goTo(chosen - 1)
          else if (event.key === "Home") goTo(0)
          else if (event.key === "End") goTo(frames.length - 1)
          else if (event.key === "PageDown") goTo(chosen + list.pageRows())
          else if (event.key === "PageUp") goTo(chosen - list.pageRows())
          else return
          event.preventDefault()
        }}
      >
        <div role="none" className="relative" style={{ height: list.height }}>
          {frames.slice(list.first, list.end).map((one, offset) => {
            const place = list.first + offset
            return (
              <FrameRow
                key={one.number}
                id={`${id}-${place}`}
                frame={one}
                count={frames.length}
                top={list.topOf(place)}
                isChosen={place === chosen}
                onChoose={() => setChosen(place)}
              />
            )
          })}
        </div>
      </div>
      {page.error !== null && (
        <Notice
          isWarning
        >{`${r("frames.failed")}: ${inert(page.error)}`}</Notice>
      )}
      {(next !== null || page.error !== null) && (
        <Button
          variant="ghost"
          size="sm"
          className="shrink-0 border-t"
          onClick={() => (page.error === null ? setCursor(next) : page.retry())}
        >
          {r("frames.more")}
        </Button>
      )}
      {frame && <FrameContent key={frame.number} frame={frame} />}
    </div>
  )
}

function FrameRow({
  id,
  frame,
  count,
  top,
  isChosen,
  onChoose,
}: {
  id: string
  frame: Frame
  count: number
  top: number
  isChosen: boolean
  onChoose: () => void
}) {
  const { number, direction, at_ms, type, size, payload } = frame
  const isSent = direction === "sent"
  const DirectionIcon = isSent ? ArrowUpRightIcon : ArrowDownLeftIcon
  const texts = {
    direction: r(`frames.${direction}`),
    time: formatDuration(at_ms),
    type: r(`frame.${type}`),
    size: formatSize(size),
  }
  return (
    <div
      id={id}
      role="option"
      aria-selected={isChosen}
      aria-posinset={number}
      aria-setsize={count}
      style={{ top, height: ROW_HEIGHT }}
      className={cn(
        "absolute inset-x-0 flex items-center gap-2 border-b px-2 text-2xs",
        isChosen &&
          "bg-accent group-focus-visible/list:outline-2 group-focus-visible/list:-outline-offset-2 group-focus-visible/list:outline-ring"
      )}
      onClick={onChoose}
    >
      <span className="w-16 shrink-0 text-right text-muted-foreground tabular-nums">
        {texts.time}
      </span>{" "}
      <span
        className={cn(
          "flex w-20 shrink-0 items-center gap-1",
          isSent ? "text-info" : "text-success"
        )}
      >
        <DirectionIcon aria-hidden="true" className="size-3" />
        {texts.direction}
      </span>{" "}
      <span className="hidden w-12 shrink-0 @min-[420px]/pane:inline">
        {texts.type}
      </span>{" "}
      <span className="min-w-0 flex-1 truncate">
        <UntrustedText
          text={textOf(payload.subarray(0, SHOWN))}
          limit={SHOWN}
        />
      </span>{" "}
      <span className="shrink-0 text-muted-foreground tabular-nums">
        {texts.size}
      </span>
    </div>
  )
}

function FrameContent({ frame }: { frame: Frame }) {
  const { payload, size, number } = frame
  const message = React.useMemo(
    () => ({ bytes: payload, headLength: 0, charset: "utf-8" as const }),
    [payload]
  )
  const isCut = payload.length < size
  const mode = isText(payload, isCut) ? "text" : "hex"
  return (
    <div className="flex h-2/5 min-h-24 shrink-0 flex-col border-t">
      {isCut && (
        <Notice>
          {r("frames.cut", {
            shown: formatSize(payload.length),
            size: formatSize(size),
          })}
        </Notice>
      )}
      <div className="min-h-0 flex-1">
        <MessageViewer
          label={r("frames.payload", { number })}
          message={message}
          mode={mode}
          isWrapped
          onCopy={(bytes) => void copyBytes(bytes, mode)}
        />
      </div>
    </div>
  )
}
