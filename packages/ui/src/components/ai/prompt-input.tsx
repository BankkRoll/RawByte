import type * as React from "react"
import { cn } from "cn"

/**
 * Where a person writes: attachments, text and controls in one frame.
 *
 * Enter sends and Shift+Enter starts a line. Keys that belong to an input method never send.
 */
export function PromptInput({
  value,
  onChange,
  onSend,
  label,
  placeholder,
  attachments,
  controls,
  isDisabled = false,
  className,
  inputRef,
}: {
  value: string
  onChange: (value: string) => void
  onSend: () => void
  label: string
  placeholder: string
  attachments?: React.ReactNode
  controls: React.ReactNode
  isDisabled?: boolean
  className?: string
  inputRef?: React.Ref<HTMLTextAreaElement>
}) {
  return (
    <div
      data-slot="prompt-input"
      className={cn(
        "@container/prompt flex w-full min-w-0 flex-col border border-input bg-background has-[textarea:focus-visible]:border-ring has-[textarea:focus-visible]:ring-2 has-[textarea:focus-visible]:ring-ring",
        className
      )}
    >
      {attachments !== undefined && (
        <div className="px-2 pt-2">{attachments}</div>
      )}
      <textarea
        ref={inputRef}
        aria-label={label}
        placeholder={placeholder}
        value={value}
        readOnly={isDisabled}
        aria-disabled={isDisabled || undefined}
        rows={2}
        className="field-sizing-content max-h-48 min-h-14 w-full resize-none bg-transparent px-2 py-2 text-xs/5 outline-none placeholder:text-muted-foreground"
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || event.shiftKey) return
          if (event.nativeEvent.isComposing || event.repeat) return
          event.preventDefault()
          onSend()
        }}
      />
      <div className="flex min-w-0 flex-wrap items-center gap-1 px-1 pb-1">
        {controls}
      </div>
    </div>
  )
}
