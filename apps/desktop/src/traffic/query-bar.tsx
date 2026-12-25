import * as React from "react"
import { MagnifyingGlassIcon, XIcon } from "@phosphor-icons/react"
import type { ProblemOutput, QueryCompleteOutput } from "@rawbyte/protocol"
import { Button } from "@rawbyte/ui/components/button"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@rawbyte/ui/components/input-group"
import { Kbd } from "@rawbyte/ui/components/kbd"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { cn } from "cn"

import { t } from "@/messages"

import type { TrafficSource } from "./source"
import { useLoaded } from "./use-loaded"

/** Wait until the person pauses, so that a half-typed word is not called wrong. */
const CHECK_DELAY = 250

const replace = (
  text: string,
  { start, end }: { start: number; end: number },
  by: string
) => text.slice(0, start) + by + text.slice(end)

/**
 * The query bar. Checks and suggestions come from the source, which owns the query language.
 *
 * @param props.query The query that the table shows.
 * @param props.onApply Runs a query that the source accepted.
 */
export function QueryBar({
  ref: input,
  source,
  query,
  shortcut,
  onApply,
}: {
  ref: React.RefObject<HTMLInputElement | null>
  source: TrafficSource
  query: string
  shortcut: string | undefined
  onApply: (query: string) => void
}) {
  const id = React.useId()
  const [draft, setDraft] = React.useState({ text: query, cursor: 0 })
  const [settled, setSettled] = React.useState(draft)
  const [isFocused, setIsFocused] = React.useState(false)
  const [isDismissed, setIsDismissed] = React.useState(true)
  const [chosen, setChosen] = React.useState<number | null>(null)
  const [problems, setProblems] = React.useState<readonly ProblemOutput[]>([])
  const { text } = draft

  React.useEffect(() => {
    const timer = setTimeout(() => setSettled(draft), CHECK_DELAY)
    return () => clearTimeout(timer)
  }, [draft])

  const wantsHelp = isFocused && !isDismissed
  const completed = useLoaded(
    wantsHelp ? `${draft.cursor} ${text}` : null,
    (signal) => source.complete(text, draft.cursor, signal)
  )
  const checked = useLoaded(
    wantsHelp && settled.text !== "" ? settled.text : null,
    (signal) => source.check(settled.text, signal)
  )
  const suggestions = completed.value?.suggestions.slice(0, 8) ?? []
  const shownProblems =
    problems.length > 0
      ? problems
      : settled.text === text
        ? (checked.value?.problems ?? [])
        : []
  const hasList = wantsHelp && suggestions.length > 0
  const isOpen = isFocused && (hasList || shownProblems.length > 0)
  const active = hasList && chosen !== null ? suggestions[chosen] : undefined

  const change = (next: string, cursor: number) => {
    setDraft({ text: next, cursor })
    setProblems([])
    setChosen(null)
    setIsDismissed(false)
  }

  const put = (next: string, cursor: number) => {
    change(next, cursor)
    requestAnimationFrame(() => {
      input.current?.focus()
      input.current?.setSelectionRange(cursor, cursor)
    })
  }

  const insert = (completion: QueryCompleteOutput, index: number) => {
    const suggestion = completion.suggestions[index]
    if (!suggestion) return
    const { range } = completion
    put(
      replace(text, range, suggestion.text),
      range.start + suggestion.text.length
    )
  }

  const apply = async () => {
    const wanted = text
    try {
      const answer = await source.check(wanted, new AbortController().signal)
      if (answer.problems.length > 0) {
        setProblems(answer.problems)
        return
      }
      setIsDismissed(true)
      onApply(wanted)
    } catch (error) {
      setProblems([
        {
          code: "failed",
          message: error instanceof Error ? error.message : String(error),
          fix: null,
          range: { start: 0, end: 0 },
        },
      ])
    }
  }

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    const step =
      event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0
    if (step !== 0 && hasList) {
      const from = chosen ?? (step > 0 ? -1 : 0)
      setChosen((from + step + suggestions.length) % suggestions.length)
    } else if (
      (event.key === "Tab" && !event.shiftKey && hasList) ||
      (event.key === "Enter" && active)
    ) {
      if (completed.value) insert(completed.value, chosen ?? 0)
    } else if (event.key === "Enter") void apply()
    else if (event.key === "Escape" && isOpen) {
      setIsDismissed(true)
      setProblems([])
    } else return
    event.preventDefault()
  }

  return (
    <div
      className="relative flex h-[calc(var(--control-height)+0.75rem)] shrink-0 items-center border-b px-(--pane-padding)"
      onFocus={() => setIsFocused(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) {
          setIsFocused(false)
        }
      }}
    >
      <InputGroup className="h-(--control-height)">
        <InputGroupAddon>
          <MagnifyingGlassIcon />
        </InputGroupAddon>
        <InputGroupInput
          ref={input}
          role="combobox"
          aria-label={t("query.label")}
          aria-expanded={hasList}
          aria-controls={hasList ? `${id}-list` : undefined}
          aria-autocomplete="list"
          aria-activedescendant={active ? `${id}-${String(chosen)}` : undefined}
          aria-invalid={shownProblems.length > 0 || undefined}
          aria-describedby={`${id}-hint ${id}-problems`}
          placeholder={t("query.placeholder")}
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          value={text}
          onChange={(event) =>
            change(
              event.target.value,
              event.target.selectionStart ?? event.target.value.length
            )
          }
          onKeyDown={onKeyDown}
        />
        <InputGroupAddon align="inline-end">
          {text !== "" && (
            <InputGroupButton
              size="icon-xs"
              aria-label={t("query.clear")}
              onClick={() => {
                put("", 0)
                onApply("")
              }}
            >
              <XIcon />
            </InputGroupButton>
          )}
          {shortcut && <Kbd>{shortcut}</Kbd>}
        </InputGroupAddon>
      </InputGroup>
      <span id={`${id}-hint`} hidden>
        {t("query.hint")}
      </span>
      <div
        className={cn(
          "absolute inset-x-(--pane-padding) top-full z-20 -mt-1 max-h-80 overflow-y-auto border bg-popover text-xs/5 text-popover-foreground",
          !isOpen && "hidden"
        )}
      >
        <div id={`${id}-problems`} role="status">
          {isOpen &&
            shownProblems.map((problem, index) => (
              <Problem
                key={index}
                text={text}
                problem={problem}
                onFix={(range, by) =>
                  put(replace(text, range, by), range.start + by.length)
                }
              />
            ))}
        </div>
        {hasList && (
          <ul
            id={`${id}-list`}
            role="listbox"
            aria-label={t("query.suggestions")}
          >
            {suggestions.map((suggestion, index) => (
              <li
                key={index}
                id={`${id}-${index}`}
                role="option"
                aria-selected={index === chosen}
                className="flex h-7 cursor-default items-center gap-3 px-2 hover:bg-muted aria-selected:bg-accent aria-selected:text-accent-foreground"
                // The input must keep the focus while the pointer chooses.
                onPointerDown={(event) => event.preventDefault()}
                onClick={() => {
                  if (completed.value) insert(completed.value, index)
                }}
              >
                <UntrustedText
                  text={suggestion.text}
                  limit={100}
                  className="shrink-0"
                />
                <span className="truncate text-muted-foreground">
                  {suggestion.help}
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}

/** One mistake: the query with the wrong word marked, the reason and the correction. */
function Problem({
  text,
  problem,
  onFix,
}: {
  text: string
  problem: ProblemOutput
  onFix: (range: { start: number; end: number }, by: string) => void
}) {
  const { range, message, fix } = problem
  const wrong = text.slice(range.start, range.end)
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b px-2 py-1 last:border-b-0">
      <span className="min-w-0 flex-1 basis-60">
        {range.end > range.start && (
          <span className="block truncate text-muted-foreground">
            <UntrustedText text={text.slice(0, range.start)} limit={200} />
            <mark
              data-problem=""
              className="bg-destructive text-destructive-foreground"
            >
              <UntrustedText text={wrong} limit={100} />
            </mark>
            <UntrustedText text={text.slice(range.end)} limit={200} />
          </span>
        )}
        <span className="block text-destructive">{message}</span>
      </span>
      {fix && (
        <Button
          variant="outline"
          size="sm"
          onClick={() => onFix(fix.range, fix.text)}
        >
          {t("query.useFix", { text: fix.text })}
        </Button>
      )}
    </div>
  )
}
