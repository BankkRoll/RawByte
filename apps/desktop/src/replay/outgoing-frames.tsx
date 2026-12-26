import * as React from "react"
import {
  ArrowDownIcon,
  ArrowUpIcon,
  PlusIcon,
  TrashIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { Switch } from "@rawbyte/ui/components/switch"
import { toast } from "sonner"

import { BytesPreview } from "@/decoder/bytes-view"
import { ExactTextarea } from "@/decoder/exact-textarea"
import { d } from "@/messages/decoder"
import { r } from "@/messages/replay"
import { bytesOf, exactTextOf } from "@/traffic/format/bytes"
import { Notice } from "@/traffic/inspector/notice"

import { EDITED_BYTES } from "./field-editor"
import type { Draft, FrameType, OutgoingFrame } from "./source"
import type { EditName } from "./tab-work"

const TYPES = [
  "text",
  "binary",
  "ping",
  "pong",
  "close",
] as const satisfies readonly FrameType[]

/** Longest pause before a message, in milliseconds. */
const MOST_PAUSE = 3_600_000

type Conversation = NonNullable<Draft["conversation"]>

/** Edits the messages that are sent after the connection opens. */
export function OutgoingFrames({
  conversation,
  isReadOnly,
  isAvailable,
  onChange,
}: {
  conversation: Conversation
  isReadOnly: boolean
  /** Whether the engine can send this kind of conversation. */
  isAvailable: boolean
  onChange: (conversation: Conversation, name: EditName) => void
}) {
  const id = React.useId()
  const { frames, kind, keeps_timing } = conversation
  const set = (next: readonly OutgoingFrame[], name: EditName = null) =>
    onChange({ ...conversation, frames: next }, name)
  const change = (
    index: number,
    part: Partial<OutgoingFrame>,
    name: EditName
  ) =>
    set(
      frames.map((frame, at) => (at === index ? { ...frame, ...part } : frame)),
      name
    )
  const move = (index: number, to: number) => {
    const next = [...frames]
    next.splice(to, 0, ...next.splice(index, 1))
    set(next)
  }
  return (
    <div className="flex size-full min-h-0 flex-col">
      {!isAvailable && <Notice isWarning>{r("frames.unavailable")}</Notice>}
      <div className="flex h-8 shrink-0 items-center gap-2 border-b px-2">
        <Switch
          id={id}
          size="sm"
          checked={keeps_timing}
          disabled={isReadOnly}
          onCheckedChange={(isOn) =>
            onChange({ ...conversation, keeps_timing: isOn }, null)
          }
        />
        <Label htmlFor={id} className="min-w-0 flex-1 truncate text-2xs">
          {r("frames.timing")}
        </Label>
        {!isReadOnly && (
          <Button
            variant="outline"
            size="xs"
            onClick={() =>
              set([
                ...frames,
                {
                  type: kind === "grpc" ? "binary" : "text",
                  after_ms: 0,
                  payload: new Uint8Array(),
                },
              ])
            }
          >
            <PlusIcon />
            {r("frames.add")}
          </Button>
        )}
      </div>
      <ol
        aria-label={r("frames.outgoing")}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
      >
        {frames.length === 0 && (
          <li className="p-2 text-muted-foreground">{r("frames.empty")}</li>
        )}
        {frames.map((frame, index) => (
          <FrameItem
            key={index}
            frame={frame}
            number={index + 1}
            count={frames.length}
            hasTypes={kind === "websocket"}
            isReadOnly={isReadOnly}
            onChange={(part, name) =>
              change(index, part, name && `${name} ${index}`)
            }
            onMove={(step) => move(index, index + step)}
            onRemove={() => set(frames.filter((_, at) => at !== index))}
          />
        ))}
      </ol>
    </div>
  )
}

function FrameItem({
  frame,
  number,
  count,
  hasTypes,
  isReadOnly,
  onChange,
  onMove,
  onRemove,
}: {
  frame: OutgoingFrame
  number: number
  count: number
  hasTypes: boolean
  isReadOnly: boolean
  onChange: (part: Partial<OutgoingFrame>, name: EditName) => void
  onMove: (step: -1 | 1) => void
  onRemove: () => void
}) {
  const { payload, type, after_ms } = frame
  const label = r("frames.payload", { number })
  const text = payload.length > EDITED_BYTES ? null : exactTextOf(payload)
  return (
    <li
      data-frame={number}
      className="flex flex-col gap-1 border-b p-2 [contain-intrinsic-size:auto_6rem] [content-visibility:auto]"
    >
      <div className="flex flex-wrap items-center gap-1">
        <span className="w-6 shrink-0 text-right text-2xs text-muted-foreground tabular-nums">
          {number}
        </span>
        {hasTypes && (
          <Select
            value={type}
            disabled={isReadOnly}
            onValueChange={(value) => {
              const next = TYPES.find((known) => known === value)
              if (next) onChange({ type: next }, null)
            }}
          >
            <SelectTrigger
              size="sm"
              aria-label={r("frames.type", { number })}
              className="w-24"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {TYPES.map((known) => (
                <SelectItem key={known} value={known}>
                  {r(`frame.${known}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Input
          aria-label={r("frames.after", { number })}
          inputMode="numeric"
          readOnly={isReadOnly}
          className="h-6 w-20 text-right tabular-nums"
          value={String(after_ms)}
          onChange={({ target }) => {
            const pause = Number(target.value.replace(/\D/g, ""))
            onChange({ after_ms: Math.min(MOST_PAUSE, pause) }, "after")
          }}
        />
        <span
          aria-hidden="true"
          className="flex-1 text-2xs text-muted-foreground"
        >
          {r("frames.afterShort")}
        </span>
        {!isReadOnly && (
          <>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={r("frames.up", { number })}
              disabled={number === 1}
              onClick={() => onMove(-1)}
            >
              <ArrowUpIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={r("frames.down", { number })}
              disabled={number === count}
              onClick={() => onMove(1)}
            >
              <ArrowDownIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={r("frames.remove", { number })}
              onClick={onRemove}
            >
              <TrashIcon />
            </Button>
          </>
        )}
      </div>
      {text === null ? (
        <>
          <p className="text-2xs text-muted-foreground">
            {r("frames.notText")}
          </p>
          <BytesPreview bytes={payload} label={label} mode="hex" />
        </>
      ) : (
        <ExactTextarea
          aria-label={label}
          className="max-h-48 min-h-8 overflow-auto wrap-anywhere"
          readOnly={isReadOnly}
          value={text}
          onChange={(next) => onChange({ payload: bytesOf(next) }, "payload")}
          onBrokenPaste={() => toast.error(d("input.brokenPaste"))}
        />
      )}
    </li>
  )
}
