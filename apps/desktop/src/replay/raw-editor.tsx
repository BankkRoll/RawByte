import * as React from "react"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"
import { toast } from "sonner"

import { BytesView } from "@/decoder/bytes-view"
import { ExactTextarea } from "@/decoder/exact-textarea"
import { HexField } from "@/decoder/hex-field"
import { countHidden } from "@/decoder/readable"
import { d } from "@/messages/decoder"
import { r } from "@/messages/replay"
import { bytesOf, exactTextOf } from "@/traffic/format/bytes"
import { formatCount, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"
import { memoryDocument } from "@/traffic/message-document"

import { EDITED_BYTES } from "./field-editor"
import { countLineEnds } from "./request"
import type { Draft } from "./source"

const FORMS = ["text", "hex"] as const
const ENDS = { crlf: "\r\n", lf: "\n" } as const

const NO_BYTES = new Uint8Array()

const refusePaste = () => toast.error(d("input.brokenPaste"))

/** What the editor calls its content. */
export type EditorWords = { text: string; hex: string; large: string }

const REQUEST_WORDS: EditorWords = {
  text: r("raw.label"),
  hex: r("raw.hexLabel"),
  large: r("raw.large", { size: formatSize(EDITED_BYTES) }),
}

/** Edits exact bytes, as text or as hex. */
export function RawEditor({
  draft,
  name,
  revision,
  isReadOnly,
  words = REQUEST_WORDS,
  onChange,
  onUndo,
  onRedo,
}: {
  draft: Pick<Draft, "message" | "protocol">
  /** Names the request, so that another one starts at its first byte. */
  name: string
  /** Counts changes from outside the field. */
  revision: number
  isReadOnly: boolean
  /** Leave out for a request of Replay. */
  words?: EditorWords
  onChange: (message: Uint8Array, isPasted: boolean) => void
  onUndo: () => void
  onRedo: () => void
}) {
  const { message, protocol } = draft
  const [form, setForm] = React.useState<(typeof FORMS)[number]>("text")
  const [lineEnd, setLineEnd] = React.useState<keyof typeof ENDS>("crlf")
  const isLarge = message.length > EDITED_BYTES
  const text = React.useMemo(
    () => (isLarge ? null : exactTextOf(message)),
    [message, isLarge]
  )
  const hidden = React.useMemo(
    () => (text === null ? 0 : countHidden(text)),
    [text]
  )
  const ends = React.useMemo(() => countLineEnds(message), [message])
  const isViewed = isLarge || (form === "text" && text === null)
  const document = React.useMemo(
    () => memoryDocument(NO_BYTES, message),
    [message]
  )

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex min-h-8 shrink-0 flex-wrap items-center gap-2 border-b px-2 py-1 text-2xs text-muted-foreground">
        <ToggleGroup
          type="single"
          size="sm"
          value={form}
          aria-label={r("raw.form")}
          onValueChange={(value) => {
            const next = FORMS.find((known) => known === value)
            if (next) setForm(next)
          }}
        >
          {FORMS.map((known) => (
            <ToggleGroupItem key={known} value={known}>
              {r(`raw.${known}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        {form === "text" && !isViewed && !isReadOnly && (
          <span className="flex items-center gap-2">
            {r("raw.enter")}
            <ToggleGroup
              type="single"
              size="sm"
              value={lineEnd}
              aria-label={r("raw.enter")}
              onValueChange={(value) => {
                if (value === "crlf" || value === "lf") setLineEnd(value)
              }}
            >
              <ToggleGroupItem value="crlf">{r("raw.crlf")}</ToggleGroupItem>
              <ToggleGroupItem value="lf">{r("raw.lf")}</ToggleGroupItem>
            </ToggleGroup>
          </span>
        )}
        <span className="min-w-0 flex-1 text-right tabular-nums">
          {formatSize(message.length)}
        </span>
      </div>
      {protocol === "http2" && <Notice>{r("raw.http2")}</Notice>}
      {isLarge ? (
        <Notice>{words.large}</Notice>
      ) : (
        isViewed && <Notice isWarning>{r("raw.notText")}</Notice>
      )}
      <div className="min-h-0 flex-1">
        {isViewed || (isReadOnly && form === "hex") ? (
          <BytesView
            name={`${name} ${revision} ${message.length}`}
            document={document}
            label={form === "text" ? words.text : words.hex}
            mode={form}
          />
        ) : form === "text" && text !== null ? (
          <ExactTextarea
            aria-label={words.text}
            className="field-sizing-fixed size-full overflow-auto border-0 wrap-anywhere"
            readOnly={isReadOnly}
            value={text}
            lineEnd={ENDS[lineEnd]}
            onChange={(next, isPasted) => onChange(bytesOf(next), isPasted)}
            onBrokenPaste={refusePaste}
            onKeyDown={(event) => {
              if (isReadOnly && event.key === "Enter") event.preventDefault()
              if (!event.ctrlKey && !event.metaKey) return
              // The field cannot undo what was applied to the exact text.
              const key = event.key.toLowerCase()
              if (key === "y" || (key === "z" && event.shiftKey)) onRedo()
              else if (key === "z") onUndo()
              else return
              event.preventDefault()
            }}
          />
        ) : (
          <HexField
            key={`${name} ${revision}`}
            label={words.hex}
            input={message}
            onChange={(bytes) => onChange(bytes, false)}
          />
        )}
      </div>
      <p
        data-testid="line-ends"
        className="shrink-0 border-t bg-card px-2 py-1 text-2xs/4 text-muted-foreground tabular-nums"
      >
        {r("raw.ends", {
          crlf: formatCount(ends.crlf),
          lf: formatCount(ends.lf),
          cr: formatCount(ends.cr),
        })}
      </p>
      {hidden > 0 && !isViewed && form === "text" && (
        <p
          role="note"
          className="shrink-0 border-t bg-card px-2 py-1 text-2xs/4 text-warning"
        >
          {d("input.hidden", { count: formatCount(hidden) })}
        </p>
      )}
    </div>
  )
}
