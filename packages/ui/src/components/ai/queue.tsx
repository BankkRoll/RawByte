import type * as React from "react"
import { ArrowUpIcon, XIcon } from "@phosphor-icons/react"

import { Button } from "@rawbyte/ui/components/button"

/**
 * Messages that wait for their turn, next one first.
 *
 * @param props.labels Text for the list and for the buttons of one entry.
 */
export function Queue({
  title,
  entries,
  labels,
  onMoveUp,
  onRemove,
}: {
  title: string
  entries: readonly { id: string; text: React.ReactNode }[]
  labels: { moveUp: string; remove: string }
  onMoveUp: (id: string) => void
  onRemove: (id: string) => void
}) {
  return (
    <section
      data-slot="queue"
      aria-label={title}
      className="min-w-0 border-t text-xs/5"
    >
      <p className="px-3 pt-1 text-2xs text-muted-foreground">{title}</p>
      <ol className="max-h-28 overflow-y-auto pb-1">
        {entries.map(({ id, text }, index) => (
          <li key={id} className="flex min-w-0 items-center gap-1 pr-2 pl-3">
            <span className="w-4 shrink-0 text-2xs text-muted-foreground tabular-nums">
              {index + 1}
            </span>
            <span className="min-w-0 flex-1 truncate">{text}</span>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={labels.moveUp}
              disabled={index === 0}
              onClick={() => onMoveUp(id)}
            >
              <ArrowUpIcon />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={labels.remove}
              onClick={() => onRemove(id)}
            >
              <XIcon />
            </Button>
          </li>
        ))}
      </ol>
    </section>
  )
}
