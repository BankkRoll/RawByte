import type * as React from "react"
import {
  BroadcastIcon,
  BugIcon,
  FileArrowUpIcon,
  FileTextIcon,
  type Icon,
  LightbulbIcon,
  PulseIcon,
} from "@phosphor-icons/react"

import {
  HoverCard,
  HoverCardContent,
  HoverCardTrigger,
} from "@rawbyte/ui/components/hover-card"

/** What a source is. A `disk_file` comes from outside the project. */
export type SourceKind =
  "exchange" | "finding" | "file" | "disk_file" | "fact" | "callback"

const ICONS: Readonly<Record<SourceKind, Icon>> = {
  exchange: PulseIcon,
  finding: BugIcon,
  file: FileTextIcon,
  disk_file: FileArrowUpIcon,
  fact: LightbulbIcon,
  callback: BroadcastIcon,
}

/** Shows what kind of evidence something is. */
export function SourceIcon({ kind }: { kind: SourceKind }) {
  const KindIcon = ICONS[kind]
  return (
    <KindIcon
      aria-hidden="true"
      className="size-3.5 shrink-0 text-muted-foreground"
    />
  )
}

/** One line that opens the exact evidence. */
export function SourceLink({
  kind,
  mark,
  kindName,
  children,
  onOpen,
}: {
  kind: SourceKind
  /** The number that the text uses. */
  mark?: string
  kindName: string
  children: React.ReactNode
  onOpen: () => void
}) {
  return (
    <button
      type="button"
      data-slot="source-link"
      className="flex h-6 w-full min-w-0 cursor-pointer items-center gap-2 px-1 text-left text-xs/5 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      onClick={onOpen}
    >
      {mark !== undefined && (
        <span className="shrink-0 text-2xs text-muted-foreground">
          [{mark}]
        </span>
      )}
      <SourceIcon kind={kind} />
      <span className="sr-only">{kindName}: </span>
      <span className="min-w-0 truncate">{children}</span>
    </button>
  )
}

/**
 * A number in the text that shows its evidence and opens it.
 *
 * @param props.label Full name for assistive technology, such as "Source 1: GET /orders".
 */
export function InlineCitation({
  mark,
  label,
  preview,
  onOpen,
}: {
  mark: string
  label: string
  preview: React.ReactNode
  onOpen: () => void
}) {
  return (
    <HoverCard openDelay={200} closeDelay={100}>
      <HoverCardTrigger asChild>
        <button
          type="button"
          data-slot="inline-citation"
          aria-label={label}
          className="mx-0.5 inline-flex h-4 min-w-4 cursor-pointer items-center justify-center border bg-muted px-1 align-text-top text-2xs outline-none hover:border-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onClick={onOpen}
        >
          {mark}
        </button>
      </HoverCardTrigger>
      <HoverCardContent className="w-80 max-w-[calc(100vw-1rem)] gap-1 text-xs/5">
        {preview}
      </HoverCardContent>
    </HoverCard>
  )
}
