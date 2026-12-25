import * as React from "react"
import { CaretLeftIcon, CaretRightIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { MessageViewer } from "@rawbyte/ui/components/message-viewer"
import type { Charset } from "@rawbyte/ui/lib/message-lines"
import type { Syntax } from "@rawbyte/ui/lib/message-syntax"

import { t } from "@/messages"
import { ErrorState, LoadingState } from "@/states/screen-states"

import { copyBytes } from "../clipboard"
import { formatCount } from "../formats"
import { loadPart, type MessageDocument, PART_BYTES } from "../message-document"
import { useLoaded } from "../use-loaded"
import { Notice } from "./notice"
import type { Find } from "./use-find"

/** Shows one part of a document at a time, and follows Find to the part with the match. */
export function DocumentView({
  name,
  document,
  label,
  charset,
  mode,
  syntax,
  isWrapped,
  showHidden,
  find,
  onSelect,
}: {
  /** Names the document. Another name starts at its first part. */
  name: string
  document: MessageDocument
  label: string
  charset: Charset
  mode: "text" | "hex"
  syntax: Syntax
  isWrapped: boolean
  showHidden: boolean
  find: Find
  /** Receives a way to read the exact selected bytes and their place in the document. */
  onSelect?: React.ComponentProps<typeof MessageViewer>["onSelect"]
}) {
  const match = find.current === null ? undefined : find.matches[find.current]
  const place = `${name} ${find.place ?? ""}`
  const [chosen, setChosen] = React.useState({ place, part: 0 })
  // A part that was opened by hand stays until Find moves on.
  const part =
    chosen.place === place
      ? chosen.part
      : match
        ? Math.floor(match.offset / PART_BYTES)
        : chosen.place.startsWith(`${name} `)
          ? chosen.part
          : 0
  const { value, error, retry } = useLoaded(
    `${name} ${charset} ${part}`,
    (signal) => loadPart(document, part, charset, signal)
  )

  if (error !== null) {
    return (
      <ErrorState
        title={t("message.failedTitle")}
        reason={error}
        code="traffic.get"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={t("message.loading")} />

  const { message, start, hasMore, isDamaged } = value
  const total =
    document.bodySize === null ? null : document.head.length + document.bodySize
  const range = {
    start: formatCount(start),
    end: formatCount(start + message.bytes.length),
  }
  const show = (next: number) => setChosen({ place, part: next })
  return (
    <div className="flex size-full min-h-0 flex-col">
      {isDamaged && <Notice isWarning>{t("message.damaged")}</Notice>}
      <div className="min-h-0 flex-1">
        <MessageViewer
          key={`${name} ${part}`}
          label={label}
          message={message}
          base={start}
          mode={mode}
          syntax={syntax}
          isWrapped={isWrapped}
          showHidden={showHidden}
          matches={find.matches}
          currentMatch={find.current}
          {...(onSelect && { onSelect })}
          onCopy={(bytes) =>
            void copyBytes(bytes, mode === "hex" ? "hex" : "text")
          }
        />
      </div>
      {(part > 0 || hasMore) && (
        <div className="flex h-7 shrink-0 items-center gap-1 border-t px-2 text-2xs text-muted-foreground tabular-nums">
          <span className="min-w-0 flex-1 truncate">
            {total === null
              ? t("message.partUnknown", range)
              : t("message.part", { ...range, total: formatCount(total) })}
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={t("message.previousPart")}
            disabled={part === 0}
            onClick={() => show(part - 1)}
          >
            <CaretLeftIcon />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={t("message.nextPart")}
            disabled={!hasMore}
            onClick={() => show(part + 1)}
          >
            <CaretRightIcon />
          </Button>
        </div>
      )}
    </div>
  )
}
