import * as React from "react"

import { t } from "@/messages"

import type { FindQuery } from "../traffic-context"
import { useLoaded } from "../use-loaded"
import type { FindMatch, FindResult } from "../source"

/** Longest search before it is stopped, in milliseconds. */
const TIME_LIMIT = 10_000
const TYPING_DELAY = 200

/** The state of Find in one message. */
export type Find = {
  matches: readonly FindMatch[]
  hasMore: boolean
  /** Index of the match in view, or null without one. */
  current: number | null
  /** Changes when another match comes into view. */
  place: string | null
  go: (step: number) => void
  error: string | null
  isSearching: boolean
}

const NONE: readonly FindMatch[] = []

/**
 * Searches a message while Find is open.
 *
 * @param key Names the message in its current form, or null while Find is closed.
 * @param query What to look for.
 * @param find Searches it.
 */
export function useFind(
  key: string | null,
  query: FindQuery,
  find: (query: FindQuery, signal: AbortSignal) => Promise<FindResult>
): Find {
  const [settled, setSettled] = React.useState(query)
  React.useEffect(() => {
    const timer = setTimeout(() => setSettled(query), TYPING_DELAY)
    return () => clearTimeout(timer)
  }, [query])

  const searchKey =
    key === null || settled.pattern === ""
      ? null
      : `${key} ${JSON.stringify(settled)}`
  const { value, error, isLoading } = useLoaded(
    searchKey,
    (signal) => find(settled, signal),
    { timeout: TIME_LIMIT, message: t("find.tooLong") }
  )
  const [chosen, setChosen] = React.useState({ key: "", index: 0 })
  const matches = value?.matches ?? NONE
  const index = chosen.key === searchKey ? chosen.index : 0
  const current = matches.length === 0 ? null : index

  return {
    matches,
    hasMore: value?.more ?? false,
    current,
    place: current === null ? null : `${searchKey ?? ""} ${current}`,
    go: (step) => {
      if (searchKey === null || matches.length === 0) return
      setChosen({
        key: searchKey,
        index: (index + step + matches.length) % matches.length,
      })
    },
    error,
    isSearching: isLoading || (key !== null && settled !== query),
  }
}
