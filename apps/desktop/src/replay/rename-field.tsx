import * as React from "react"
import { Input } from "@rawbyte/ui/components/input"

/** Longest name, in characters. */
const MOST = 100

/**
 * Edits a name in its place. Enter or leaving the field keeps it, and Escape does not.
 *
 * @param props.onDone Receives the new name, or null when nothing should change.
 */
export function RenameField({
  label,
  value,
  onDone,
}: {
  label: string
  value: string
  onDone: (name: string | null) => void
}) {
  const [text, setText] = React.useState(value)
  const isOver = React.useRef(false)
  const end = (name: string | null) => {
    // Removing the field also takes the focus away, which must not count as a second answer.
    if (isOver.current) return
    isOver.current = true
    onDone(name)
  }
  return (
    <Input
      autoFocus
      aria-label={label}
      value={text}
      maxLength={MOST}
      autoComplete="off"
      spellCheck={false}
      className="h-6 min-w-0 flex-1 px-1"
      onFocus={({ target }) => target.select()}
      onChange={({ target }) => setText(target.value)}
      onBlur={() => end(text.trim() === value ? null : text.trim())}
      onKeyDown={(event) => {
        event.stopPropagation()
        if (event.key === "Enter") end(text.trim())
        else if (event.key === "Escape") end(null)
        else return
        event.preventDefault()
      }}
    />
  )
}
