import * as React from "react"
import { XIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Textarea } from "@rawbyte/ui/components/textarea"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"
import { toast } from "sonner"

import { d } from "@/messages/decoder"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { bytesOf, exactTextOf } from "@/traffic/format/bytes"
import { formatCount, formatSize } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"
import { memoryDocument } from "@/traffic/message-document"

import { BytesView } from "./bytes-view"
import { useDecoderState } from "./decoder-context"
import { countReturns, isWellFormed } from "./exact-text"
import { ExactTextarea } from "./exact-textarea"
import { readHex } from "./hex"
import { countHidden } from "./readable"
import type { DecoderStore } from "./store"

/** Largest input that is edited in a text field, in bytes. A longer one would slow down typing. */
export const EDITED_BYTES = 65_536

const FORMS = ["text", "hex"] as const
type Form = (typeof FORMS)[number]

const refusePaste = () => toast.error(d("input.brokenPaste"))

/** The bytes to work on, as text or as hex. */
export function InputPane({ store }: { store: DecoderStore }) {
  const { input, inputRevision } = useDecoderState(store)
  const [form, setForm] = React.useState<Form>("text")
  const ref = React.useRef<HTMLDivElement>(null)
  const isLarge = input.length > EDITED_BYTES
  const text = React.useMemo(
    () => (isLarge ? null : exactTextOf(input)),
    [input, isLarge]
  )
  const returns = text === null ? 0 : countReturns(text)
  const hidden = React.useMemo(
    () => (text === null ? 0 : countHidden(text)),
    [text]
  )
  const isViewed = isLarge || (form === "text" && text === null)

  // The field that had the focus is gone when a large paste turns it into a view.
  React.useEffect(() => {
    if (isViewed && document.activeElement === document.body) {
      ref.current
        ?.querySelector<HTMLElement>("[data-slot=message-viewer]")
        ?.focus()
    }
  }, [isViewed])

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex h-8 shrink-0 items-center gap-2 border-b px-2">
        <ToggleGroup
          type="single"
          size="sm"
          value={form}
          aria-label={d("input.view")}
          onValueChange={(value) => {
            const next = FORMS.find((known) => known === value)
            if (next) setForm(next)
          }}
        >
          {FORMS.map((known) => (
            <ToggleGroupItem key={known} value={known}>
              {d(`input.${known}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <span
          data-testid="decoder-input-size"
          className="min-w-0 flex-1 truncate text-right text-2xs text-muted-foreground tabular-nums"
        >
          {input.length === 0 ? d("input.empty") : formatSize(input.length)}
        </span>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={d("input.clear")}
          disabled={input.length === 0}
          onClick={() => {
            store.setInput(new Uint8Array())
            ref.current?.querySelector("textarea")?.focus()
          }}
        >
          <XIcon />
        </Button>
      </div>
      {isLarge ? (
        <Notice>{d("input.large", { size: formatSize(EDITED_BYTES) })}</Notice>
      ) : (
        isViewed && <Notice isWarning>{d("input.notText")}</Notice>
      )}
      <div
        ref={ref}
        className="min-h-0 flex-1"
        onPaste={(event) => {
          if (!isLarge || event.defaultPrevented) return
          const added = event.clipboardData.getData("text/plain")
          if (added === "") return
          event.preventDefault()
          if (isWellFormed(added)) store.setInput(bytesOf(added))
          else refusePaste()
        }}
      >
        {isViewed ? (
          <InputView
            name={`${inputRevision} ${input.length}`}
            input={input}
            form={form}
          />
        ) : form === "text" && text !== null ? (
          <ExactTextarea
            aria-label={d("input.label")}
            placeholder={d("input.placeholder")}
            className="field-sizing-fixed size-full overflow-auto border-0 wrap-anywhere"
            value={text}
            onChange={(next, isPasted) =>
              store.setInput(bytesOf(next), isPasted ? "pasted" : "typed")
            }
            onBrokenPaste={refusePaste}
            onKeyDown={(event) => {
              // The field cannot undo a paste that was applied to the exact text.
              if (!event.ctrlKey && !event.metaKey) return
              const key = event.key.toLowerCase()
              if (key === "y" || (key === "z" && event.shiftKey)) store.redo()
              else if (key === "z") store.undo()
              else return
              event.preventDefault()
            }}
          />
        ) : (
          <HexField
            key={inputRevision}
            input={input}
            onChange={(bytes) => store.setInput(bytes, "typed")}
          />
        )}
      </div>
      {form === "text" && !isViewed && returns > 0 && (
        <div className="flex shrink-0 items-center border-t bg-card">
          <p role="note" className="min-w-0 flex-1 px-2 py-1 text-2xs/4">
            {d("input.returns", { count: formatCount(returns) })}
          </p>
          <Button
            variant="ghost"
            size="xs"
            onClick={() =>
              store.setInput(bytesOf((text ?? "").replaceAll("\r", "")))
            }
          >
            {d("input.removeReturns")}
          </Button>
        </div>
      )}
      {form === "text" && !isViewed && hidden > 0 && (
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

function InputView({
  name,
  input,
  form,
}: {
  name: string
  input: Uint8Array
  form: Form
}) {
  const document = React.useMemo(
    () => memoryDocument(new Uint8Array(), input),
    [input]
  )
  return (
    <BytesView
      name={name}
      document={document}
      label={d(form === "text" ? "input.label" : "input.hexLabel")}
      mode={form}
    />
  )
}

/** Edits bytes as hex. Text that is not complete stays in the field and changes nothing. */
function HexField({
  input,
  onChange,
}: {
  input: Uint8Array
  onChange: (bytes: Uint8Array) => void
}) {
  const errorId = React.useId()
  const [draft, setDraft] = React.useState(() => writeBytes(input, "hex"))
  const reading = readHex(draft)
  const problem = "problem" in reading ? reading : null
  return (
    <div className="flex size-full min-h-0 flex-col">
      <Textarea
        aria-label={d("input.hexLabel")}
        aria-invalid={problem !== null || undefined}
        aria-describedby={problem ? errorId : undefined}
        placeholder={d("input.hexPlaceholder")}
        className="field-sizing-fixed min-h-0 flex-1 border-0"
        spellCheck={false}
        autoComplete="off"
        value={draft}
        onChange={({ target }) => {
          setDraft(target.value)
          const next = readHex(target.value)
          if ("bytes" in next) onChange(next.bytes)
        }}
      />
      {problem && (
        <p
          id={errorId}
          role="alert"
          className="shrink-0 border-t bg-card px-2 py-1 text-2xs/4 text-destructive"
        >
          {d(
            problem.problem === "half" ? "input.hexHalf" : "input.hexCharacter",
            { at: formatCount(problem.at + 1) }
          )}
        </p>
      )}
    </div>
  )
}
