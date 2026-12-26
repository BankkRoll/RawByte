import * as React from "react"
import { PlusIcon, TrashIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { toast } from "sonner"

import { isWellFormed } from "@/decoder/exact-text"
import { ExactTextarea } from "@/decoder/exact-textarea"
import { d } from "@/messages/decoder"
import { r } from "@/messages/replay"
import { bytesOf, exactTextOf } from "@/traffic/format/bytes"
import { formatCount, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"

import {
  editRequest,
  readRequest,
  type RequestEdit,
  type RequestReading,
} from "./request"
import type { Draft } from "./source"
import type { EditName } from "./tab-work"

/** Largest text that is edited in a text field, in bytes. A longer one would slow down typing. */
export const EDITED_BYTES = 65_536

type Apply = (edit: RequestEdit, name: string) => boolean

/** A field that keeps text which cannot be put into the request, and says so. */
function PartField({
  label,
  value,
  isReadOnly,
  onApply,
}: {
  label: string
  value: string
  isReadOnly: boolean
  /** Returns false when the request stays as it is. */
  onApply: (text: string) => boolean
}) {
  const id = React.useId()
  const [refused, setRefused] = React.useState<{
    from: string
    text: string
  } | null>(null)
  const isRefused = refused?.from === value
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <Input
        aria-label={label}
        value={isRefused ? refused.text : value}
        readOnly={isReadOnly}
        aria-invalid={isRefused || undefined}
        aria-describedby={isRefused ? id : undefined}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
        onChange={({ target }) => {
          const text = target.value
          setRefused(
            isWellFormed(text) && onApply(text) ? null : { from: value, text }
          )
        }}
      />
      {isRefused && (
        <p id={id} role="alert" className="py-1 text-2xs text-destructive">
          {r("fields.refused")}
        </p>
      )}
    </div>
  )
}

/** Shows a request as fields and changes only the bytes of the field that is edited. */
export function FieldEditor({
  draft,
  isReadOnly,
  onChange,
  onRaw,
}: {
  draft: Draft
  isReadOnly: boolean
  onChange: (message: Uint8Array, name: EditName) => void
  onRaw: () => void
}) {
  const { message, protocol, is_raw } = draft
  const listRef = React.useRef<HTMLDivElement>(null)
  const reading = React.useMemo(
    () => readRequest(message, protocol, !is_raw),
    [message, protocol, is_raw]
  )
  if ("problem" in reading) {
    return <Unreadable reading={reading} protocol={protocol} onRaw={onRaw} />
  }
  const { request } = reading
  const apply: Apply = (edit, name) => {
    const next = editRequest(message, protocol, !is_raw, edit)
    if (next === null) return false
    onChange(next, name)
    return true
  }
  const focusLast = () =>
    requestAnimationFrame(() => {
      const names = listRef.current?.querySelectorAll<HTMLElement>(
        "[data-field] input:first-of-type"
      )
      names?.[names.length - 1]?.focus()
    })

  return (
    <div className="size-full overflow-y-auto overscroll-contain">
      <div className="flex items-start gap-2 border-b p-2">
        <div className="flex w-24 shrink-0">
          <PartField
            label={r("fields.method")}
            value={request.method}
            isReadOnly={isReadOnly}
            onApply={(text) => apply({ part: "method", text }, "method")}
          />
        </div>
        <PartField
          label={r("fields.path")}
          value={request.path}
          isReadOnly={isReadOnly}
          onApply={(text) => apply({ part: "path", text }, "path")}
        />
      </div>
      <div
        ref={listRef}
        role="group"
        aria-label={r("fields.list")}
        className="flex flex-col gap-1 border-b p-2"
      >
        {request.fields.map((field, index) =>
          field.name === ":method" || field.name === ":path" ? null : (
            <div
              key={index}
              data-field=""
              className="flex items-start gap-1 [contain-intrinsic-size:auto_2rem] [content-visibility:auto]"
            >
              <div className="flex w-2/5 max-w-60 shrink-0">
                <PartField
                  label={r("fields.name", { number: index + 1 })}
                  value={field.name}
                  isReadOnly={isReadOnly}
                  onApply={(text) =>
                    apply({ part: "name", index, text }, `name ${index}`)
                  }
                />
              </div>
              <PartField
                label={r("fields.value", { name: inert(field.name, 60) })}
                value={field.value}
                isReadOnly={isReadOnly}
                onApply={(text) =>
                  apply({ part: "value", index, text }, `value ${index}`)
                }
              />
              {!isReadOnly && (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={r("fields.remove", {
                    name: inert(field.name, 60),
                  })}
                  onClick={() => {
                    apply({ part: "remove", index }, "")
                    focusLast()
                  }}
                >
                  <TrashIcon />
                </Button>
              )}
            </div>
          )
        )}
        {!isReadOnly && (
          <Button
            variant="ghost"
            size="sm"
            className="self-start"
            onClick={() => {
              apply({ part: "add", name: newName(reading), value: "" }, "")
              focusLast()
            }}
          >
            <PlusIcon />
            {r("fields.add")}
          </Button>
        )}
      </div>
      <Body
        bytes={message.subarray(request.bodyStart)}
        isReadOnly={isReadOnly}
        onChange={(bytes) => apply({ part: "body", bytes }, "body")}
      />
    </div>
  )
}

/** A name that no other field has, so that the new line can be told apart. */
function newName(reading: RequestReading): string {
  const names = new Set(
    "request" in reading
      ? reading.request.fields.map(({ name }) => name.toLowerCase())
      : []
  )
  let count = 1
  while (names.has(count === 1 ? "x-new" : `x-new-${count}`)) count += 1
  return count === 1 ? "x-new" : `x-new-${count}`
}

function Body({
  bytes,
  isReadOnly,
  onChange,
}: {
  bytes: Uint8Array
  isReadOnly: boolean
  onChange: (bytes: Uint8Array) => void
}) {
  const isLarge = bytes.length > EDITED_BYTES
  const text = isLarge ? null : exactTextOf(bytes)
  return (
    <section aria-label={r("fields.body")}>
      <h3 className="flex h-7 items-center justify-between px-2 text-2xs font-medium text-muted-foreground">
        {r("fields.body")}
        <span className="font-normal tabular-nums">
          {formatSize(bytes.length)}
        </span>
      </h3>
      {isLarge ? (
        <Notice>
          {r("fields.bodyLarge", {
            size: formatSize(bytes.length),
            limit: formatSize(EDITED_BYTES),
          })}
        </Notice>
      ) : text === null ? (
        <Notice isWarning>{r("fields.bodyNotText")}</Notice>
      ) : (
        <div className="p-2 pt-0">
          <ExactTextarea
            aria-label={r("fields.bodyLabel")}
            className="max-h-96 min-h-24 overflow-auto wrap-anywhere"
            readOnly={isReadOnly}
            value={text}
            onChange={(next) => onChange(bytesOf(next))}
            onBrokenPaste={() => toast.error(d("input.brokenPaste"))}
          />
        </div>
      )}
    </section>
  )
}

function Unreadable({
  reading,
  protocol,
  onRaw,
}: {
  reading: Extract<RequestReading, { problem: string }>
  protocol: Draft["protocol"]
  onRaw: () => void
}) {
  const { problem, line } = reading
  return (
    <div
      role="status"
      className="flex size-full flex-col items-start gap-2 overflow-auto p-(--pane-padding)"
    >
      <p className="font-medium text-warning">{r("problem.title")}</p>
      <p className="max-w-lg text-muted-foreground">
        {r("problem.kept", {
          line: formatCount(line),
          problem: r(
            problem === "start" && protocol === "http2"
              ? "problem.startHttp2"
              : `problem.${problem}`
          ),
        })}
      </p>
      <Button variant="outline" onClick={onRaw}>
        {r("problem.toRaw")}
      </Button>
    </div>
  )
}
