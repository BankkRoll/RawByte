import * as React from "react"
import { Textarea } from "@rawbyte/ui/components/textarea"

import { d } from "@/messages/decoder"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { formatCount } from "@/traffic/formats"

import { readHex } from "./hex"

/** Edits bytes as hex. Text that is not complete stays in the field and changes nothing. */
export function HexField({
  label,
  input,
  onChange,
}: {
  label: string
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
        aria-label={label}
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
