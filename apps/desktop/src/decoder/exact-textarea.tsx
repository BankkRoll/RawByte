import * as React from "react"
import { Textarea } from "@rawbyte/ui/components/textarea"

import { editExact, fieldText, isWellFormed, spliceExact } from "./exact-text"

/**
 * A text field that keeps carriage returns.
 *
 * @param props.value The exact text.
 * @param props.onChange Receives the exact text after an edit, and whether it was a paste.
 * @param props.lineEnd What the Enter key writes.
 * @param props.onBrokenPaste Runs instead of a paste that would change characters.
 */
export function ExactTextarea({
  value,
  onChange,
  onBrokenPaste,
  lineEnd = "\n",
  onKeyDown,
  ...props
}: Omit<React.ComponentProps<"textarea">, "value" | "onChange" | "onPaste"> & {
  value: string
  onChange: (value: string, isPasted: boolean) => void
  onBrokenPaste: () => void
  lineEnd?: "\n" | "\r\n"
}) {
  const ref = React.useRef<HTMLTextAreaElement>(null)
  const caret = React.useRef<number | null>(null)
  React.useLayoutEffect(() => {
    if (caret.current === null) return
    ref.current?.setSelectionRange(caret.current, caret.current)
    caret.current = null
  }, [value])

  return (
    <Textarea
      ref={ref}
      spellCheck={false}
      autoComplete="off"
      autoCapitalize="off"
      autoCorrect="off"
      dir="ltr"
      {...props}
      value={fieldText(value)}
      onChange={({ target }) =>
        onChange(editExact(value, target.value, target.selectionStart), false)
      }
      onKeyDown={(event) => {
        onKeyDown?.(event)
        const isPlainEnter =
          event.key === "Enter" &&
          !event.ctrlKey &&
          !event.metaKey &&
          !event.altKey &&
          !event.nativeEvent.isComposing
        if (event.defaultPrevented || lineEnd === "\n" || !isPlainEnter) return
        event.preventDefault()
        const { selectionStart, selectionEnd } = event.currentTarget
        caret.current = selectionStart + 1
        onChange(
          spliceExact(value, selectionStart, selectionEnd, lineEnd),
          false
        )
      }}
      onPaste={(event) => {
        // A field that is read-only still hears a paste.
        if (props.readOnly) return
        const added = event.clipboardData.getData("text/plain")
        const { selectionStart, selectionEnd } = event.currentTarget
        // The browser handles short plain text itself, which keeps its own undo working.
        if (!isWellFormed(added)) {
          event.preventDefault()
          onBrokenPaste()
          return
        }
        if (!added.includes("\r") && added.length < 32_768) return
        event.preventDefault()
        caret.current = selectionStart + fieldText(added).length
        onChange(spliceExact(value, selectionStart, selectionEnd, added), true)
      }}
    />
  )
}
