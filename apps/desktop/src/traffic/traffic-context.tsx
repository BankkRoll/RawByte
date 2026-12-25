/**
 * The state of the Traffic screen that outlives its tab: query, order, columns, selection and undo.
 */
import * as React from "react"

import { ChangeHistory } from "./change-history"
import { type ChosenColumn, DEFAULT_COLUMNS } from "./columns"
import { NO_SELECTION, type Selection } from "./selection"
import { MessageSelection } from "./message-selection"
import type { SideInput, TrafficSort, TrafficSource } from "./source"
import { TrafficList } from "./traffic-list"

/** The ways to look at a message. */
export const MESSAGE_VIEWS = [
  "pretty",
  "raw",
  "hex",
  "tree",
  "rendered",
] as const

/** Names one way to look at a message. */
export type MessageView = (typeof MESSAGE_VIEWS)[number]

/** What Find looks for. */
export type FindQuery = {
  pattern: string
  isRegex: boolean
  matchCase: boolean
}

/** How messages are shown. */
export type MessageOptions = {
  isWrapped: boolean
  showHidden: boolean
  isStacked: boolean
  /** The view that was last chosen for a kind of content. */
  views: ReadonlyMap<string, MessageView>
  /** The message that Find works on, or null while it is closed. */
  findSide: SideInput | null
  /** What Find looks for. It stays when another request is selected. */
  findQuery: FindQuery
  /** Whether the field of Find should take the focus once. */
  wantsFindFocus: boolean
}

/** Everything that the parts of the screen share. */
export type Traffic = {
  source: TrafficSource
  list: TrafficList
  query: string
  setQuery: (query: string) => void
  sort: TrafficSort | null
  setSort: (sort: TrafficSort | null) => void
  isPaused: boolean
  setIsPaused: (isPaused: boolean) => void
  selection: Selection
  setSelection: React.Dispatch<React.SetStateAction<Selection>>
  columns: readonly ChosenColumn[]
  setColumns: React.Dispatch<React.SetStateAction<readonly ChosenColumn[]>>
  options: MessageOptions
  setOptions: React.Dispatch<React.SetStateAction<MessageOptions>>
  history: ChangeHistory
  /** The bytes that are selected in a message. */
  selectedBytes: MessageSelection
}

const TrafficContext = React.createContext<Traffic | null>(null)

/** Reads the traffic of the open project, or null while no engine provides any. */
export function useTraffic(): Traffic | null {
  return React.useContext(TrafficContext)
}

/** Holds the state for one source, so that it stays when the tab closes. */
export function TrafficProvider({
  source,
  children,
}: {
  source: TrafficSource | null
  children: React.ReactNode
}) {
  return source === null ? (
    children
  ) : (
    <ConnectedTraffic source={source}>{children}</ConnectedTraffic>
  )
}

function ConnectedTraffic({
  source,
  children,
}: {
  source: TrafficSource
  children: React.ReactNode
}) {
  const [query, setQuery] = React.useState("")
  const [sort, setSort] = React.useState<TrafficSort | null>(null)
  const [isPaused, setIsPaused] = React.useState(false)
  const [selection, setSelection] = React.useState<Selection>(NO_SELECTION)
  const [columns, setColumns] =
    React.useState<readonly ChosenColumn[]>(DEFAULT_COLUMNS)
  const [options, setOptions] = React.useState<MessageOptions>({
    isWrapped: true,
    showHidden: false,
    isStacked: false,
    views: new Map(),
    findSide: null,
    findQuery: { pattern: "", isRegex: false, matchCase: false },
    wantsFindFocus: false,
  })
  const [history] = React.useState(() => new ChangeHistory(source))
  const [selectedBytes] = React.useState(() => new MessageSelection())
  const list = React.useMemo(
    () => new TrafficList(source, query, sort),
    [source, query, sort]
  )
  React.useEffect(() => {
    list.start()
    return () => list.dispose()
  }, [list])
  React.useEffect(() => list.setPaused(isPaused), [list, isPaused])

  return (
    <TrafficContext
      value={{
        source,
        list,
        query,
        setQuery,
        sort,
        setSort,
        isPaused,
        setIsPaused,
        selection,
        setSelection,
        columns,
        setColumns,
        options,
        setOptions,
        history,
        selectedBytes,
      }}
    >
      {children}
    </TrafficContext>
  )
}
