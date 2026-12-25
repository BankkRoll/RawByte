import type * as React from "react"
import { XIcon } from "@phosphor-icons/react"

import { SourceIcon, type SourceKind } from "@rawbyte/ui/components/ai/sources"

/** Things from the project that go with a message. */
export function Attachments({
  label,
  children,
}: {
  label: string
  children: React.ReactNode
}) {
  return (
    <ul
      data-slot="attachments"
      aria-label={label}
      className="flex min-w-0 flex-wrap gap-1"
    >
      {children}
    </ul>
  )
}

/**
 * One attached thing.
 *
 * @param props.onRemove Shows a button that takes it out.
 */
export function AttachmentChip({
  kind,
  children,
  removeLabel,
  onOpen,
  onRemove,
}: {
  kind: SourceKind
  children: React.ReactNode
  removeLabel?: string
  onOpen?: () => void
  onRemove?: () => void
}) {
  const content = (
    <>
      <SourceIcon kind={kind} />
      <span className="min-w-0 truncate">{children}</span>
    </>
  )
  const style = "flex h-full min-w-0 items-center gap-1.5 px-1.5"
  return (
    <li className="flex h-6 max-w-60 min-w-0 items-center border bg-background text-xs/5">
      {onOpen ? (
        <button
          type="button"
          className={`${style} cursor-pointer outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring`}
          onClick={onOpen}
        >
          {content}
        </button>
      ) : (
        <span className={style}>{content}</span>
      )}
      {onRemove && (
        <button
          type="button"
          aria-label={removeLabel}
          className="flex size-6 shrink-0 cursor-pointer items-center justify-center text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onClick={onRemove}
        >
          <XIcon className="size-3" />
        </button>
      )}
    </li>
  )
}
