import * as React from "react"
import {
  CaretDownIcon,
  CaretUpIcon,
  TextAaIcon,
  AsteriskIcon,
  XIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Toggle } from "@rawbyte/ui/components/toggle"

import { t } from "@/messages"

import { formatCount } from "../formats"
import type { FindQuery, Traffic } from "../traffic-context"
import type { Find } from "./use-find"

/** Finds text in one message, and moves between the matches. */
export function FindBar({
  traffic,
  side,
  find,
  hasRegex,
  onClose,
}: {
  traffic: Traffic
  side: string
  find: Find
  /** Whether regular expressions work in the current view. */
  hasRegex: boolean
  onClose: () => void
}) {
  const { matches, hasMore, current, error, isSearching } = find
  const { findQuery: query, wantsFindFocus } = traffic.options
  const setQuery = (findQuery: FindQuery) =>
    traffic.setOptions((old) => ({ ...old, findQuery }))
  const input = React.useRef<HTMLInputElement>(null)
  // Moving through the table with Find open must leave the focus in the table.
  const takeFocus = React.useEffectEvent(() => {
    if (!wantsFindFocus) return
    input.current?.focus()
    input.current?.select()
    traffic.setOptions((old) => ({ ...old, wantsFindFocus: false }))
  })
  React.useEffect(() => takeFocus(), [wantsFindFocus])

  const status =
    query.pattern === ""
      ? ""
      : (error ??
        (isSearching
          ? t("find.searching")
          : current === null
            ? t("find.none")
            : t(hasMore ? "find.countMore" : "find.count", {
                index: formatCount(current + 1),
                count: formatCount(matches.length),
              })))

  return (
    <div className="flex shrink-0 flex-wrap items-center gap-1 border-b bg-card px-2 py-1">
      <Input
        ref={input}
        aria-label={t("find.label", { side: side.toLowerCase() })}
        className="h-6 min-w-24 flex-1"
        spellCheck={false}
        autoComplete="off"
        maxLength={1_000}
        value={query.pattern}
        onChange={(event) =>
          setQuery({ ...query, pattern: event.target.value })
        }
        onKeyDown={(event) => {
          if (event.key === "Enter") find.go(event.shiftKey ? -1 : 1)
          else if (event.key === "Escape") onClose()
          else return
          event.preventDefault()
        }}
      />
      <Toggle
        size="sm"
        className="size-6 min-w-6 p-0"
        aria-label={t("find.case")}
        title={t("find.case")}
        pressed={query.matchCase}
        onPressedChange={(matchCase) => setQuery({ ...query, matchCase })}
      >
        <TextAaIcon />
      </Toggle>
      <Toggle
        size="sm"
        className="size-6 min-w-6 p-0"
        aria-label={t("find.regex")}
        title={hasRegex ? t("find.regex") : t("find.regexUnavailable")}
        disabled={!hasRegex}
        pressed={hasRegex && query.isRegex}
        onPressedChange={(isRegex) => setQuery({ ...query, isRegex })}
      >
        <AsteriskIcon />
      </Toggle>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("action.message.findPrevious")}
        disabled={current === null}
        onClick={() => find.go(-1)}
      >
        <CaretUpIcon />
      </Button>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("action.message.findNext")}
        disabled={current === null}
        onClick={() => find.go(1)}
      >
        <CaretDownIcon />
      </Button>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("find.close")}
        onClick={onClose}
      >
        <XIcon />
      </Button>
      <span
        role="status"
        className="min-h-4 w-full truncate text-2xs/4 text-muted-foreground tabular-nums"
      >
        {status}
      </span>
    </div>
  )
}
