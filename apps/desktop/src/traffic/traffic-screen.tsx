/**
 * The Traffic screen: query bar, table and inspector.
 *
 * Responsibilities: connect the parts, turn clicks and keys on rows into a selection, and offer the
 * actions of the screen to the shared list, so that toolbar, palette, menus and shortcuts all run
 * the same code.
 */
import * as React from "react"
import {
  ArrowLineUpIcon,
  PauseIcon,
  PlayIcon,
  WarningIcon,
  XIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@rawbyte/ui/components/context-menu"
import { Spinner } from "@rawbyte/ui/components/spinner"
import type {
  RowChoice,
  VirtualTableHandle,
} from "@rawbyte/ui/components/virtual-table"
import { toast } from "sonner"

import { useActions, useScreenActions } from "@/actions/action-context"
import type { ActionId } from "@/actions/actions"
import { CommandButton } from "@/actions/command-button"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { useCapture, useCaptureView } from "@/capture/capture-context"
import { useDecoder } from "@/decoder/decoder-context"
import { t } from "@/messages"
import { c } from "@/messages/capture"
import { useReplay } from "@/replay/replay-context"
import { EmptyState, ErrorState, NoMatchState } from "@/states/screen-states"

import { useAskAgent } from "./ask-agent"
import { copyText } from "./clipboard"
import { copyCurl } from "./copy/copy-request"
import type { Shell } from "./copy/shell"
import { urlOf } from "./copy/table"
import { ColumnsDialog } from "./dialogs/columns-dialog"
import { CompareDialog } from "./dialogs/compare-dialog"
import { ExportDialog } from "./dialogs/export-dialog"
import { type MarkKind, MarksDialog } from "./dialogs/marks-dialog"
import { formatCount } from "./formats"
import { Inspector } from "./inspector/inspector"
import { QueryBar } from "./query-bar"
import { RequestTable } from "./request-table"
import {
  MAX_SELECTED,
  NO_SELECTION,
  selectOnly,
  selectRange,
  toggleRow,
} from "./selection"
import type { ExchangeId, TrafficRow } from "./source"
import { Split } from "./split"
import type { MessageOptions, Traffic } from "./traffic-context"
import type { ListState } from "./traffic-list"

type OpenDialog = MarkKind | "columns" | "export" | "compare"

const MENU: readonly (readonly ActionId[])[] = [
  ["traffic.toReplay"],
  ["traffic.tag", "traffic.color", "traffic.comment", "message.saveEvidence"],
  [
    "traffic.copyUrl",
    "traffic.copyCurlBash",
    "traffic.copyCurlCmd",
    "traffic.copyCurlPowerShell",
    "traffic.export",
    "traffic.compare",
  ],
  ["traffic.askAgent"],
]

/** Shows the traffic of the open project. */
export function TrafficScreen({ traffic }: { traffic: Traffic }) {
  const { source, list, query, setQuery, selection, setSelection } = traffic
  const { isPaused, setIsPaused, setOptions, history } = traffic
  const { run, shortcutFor } = useActions()
  const state = React.useSyncExternalStore(list.subscribe, list.getState)
  const [shown, setShown] = React.useState("table")
  const [dialog, setDialog] = React.useState<OpenDialog | null>(null)
  const queryRef = React.useRef<HTMLInputElement>(null)
  const tableRef = React.useRef<VirtualTableHandle>(null)

  const changes = React.useSyncExternalStore(
    history.subscribe,
    history.getState
  )

  const { activeIndex, choose, chooseAll, open } = useRowChoice(traffic, state)
  const rows = [...selection.rows.values()]
  const active = selection.active
  const activeRow =
    (activeIndex === null ? undefined : list.rowAt(activeIndex)) ??
    (active === null ? undefined : selection.rows.get(active))
  // Without this, the inspector would empty itself when the row is scrolled far away.
  const lastActive = useLast(activeRow, active)

  const { selectedBytes } = traffic
  const decoder = useDecoder()
  const replay = useReplay()
  const hasBytes = React.useSyncExternalStore(
    selectedBytes.subscribe,
    selectedBytes.isSet
  )

  const noRows = rows.length === 0 ? t("unavailable.noSelection") : undefined
  const notOne = rows.length === 1 ? undefined : t("unavailable.oneOnly")
  const [one] = rows
  const curl = (shell: Shell) => ({
    run: () => {
      if (one) void copyCurl(source, one, shell)
    },
    reason: noRows ?? notOne,
  })
  const opens = (name: OpenDialog, reason?: string) => ({
    run: () => setDialog(name),
    reason,
  })
  const flips = (name: "isWrapped" | "showHidden" | "isStacked") => ({
    run: () =>
      setOptions((old: MessageOptions) => ({ ...old, [name]: !old[name] })),
  })
  const missing = {
    run: () => undefined,
    reason: t("unavailable.notInTraffic"),
  }
  const showNewest = () => {
    void list.showNew()
    tableRef.current?.scrollTo(0)
  }

  const sendToReplay = async () => {
    try {
      await replay?.createFrom(rows.map(({ id }) => id))
      run("go.replay")
    } catch (error) {
      toast.error(t("traffic.toReplayFailed"), {
        description: error instanceof Error ? error.message : String(error),
      })
    }
  }

  const askAgent = useAskAgent(traffic, rows, lastActive)
  useScreenActions({
    ...askAgent,
    "traffic.query": {
      run: () => {
        queryRef.current?.focus()
        queryRef.current?.select()
      },
    },
    "traffic.pause": { run: () => setIsPaused(!isPaused) },
    "traffic.latest": {
      run: showNewest,
      reason: state.waiting === null ? t("unavailable.newestShown") : undefined,
    },
    "traffic.columns": opens("columns"),
    "traffic.export": opens("export", noRows),
    "traffic.compare": opens(
      "compare",
      rows.length === 2 ? undefined : t("unavailable.twoOnly")
    ),
    "traffic.tag": opens("tags", noRows),
    "traffic.color": opens("color", noRows),
    "traffic.comment": opens("comment", noRows),
    "message.saveEvidence": opens("pin", noRows),
    "traffic.copyUrl": {
      run: () => void copyText(rows.map(urlOf).join("\n")),
      reason: noRows,
    },
    "traffic.copyCurlBash": curl("bash"),
    "traffic.copyCurlCmd": curl("cmd"),
    "traffic.copyCurlPowerShell": curl("powershell"),
    "traffic.saveView": missing,
    "traffic.group": missing,
    "traffic.toReplay": {
      run: () => void sendToReplay(),
      reason: replay ? noRows : t("unavailable.engine"),
    },
    "traffic.toFuzz": missing,
    "message.toDecoder": {
      run: () => {
        const bytes = selectedBytes.read()
        if (!bytes || !decoder) return
        decoder.setInput(bytes)
        run("go.decoder")
      },
      reason: !decoder
        ? t("unavailable.engine")
        : hasBytes
          ? undefined
          : t("unavailable.noBytes"),
    },
    "message.find": {
      run: () => {
        setShown("inspector")
        setOptions((old) => ({
          ...old,
          findSide: old.findSide ?? "response",
          wantsFindFocus: true,
        }))
      },
      reason: lastActive === null ? t("unavailable.noSelection") : undefined,
    },
    "message.findNext": {
      run: () => undefined,
      reason: t("unavailable.noFind"),
    },
    "message.findPrevious": {
      run: () => undefined,
      reason: t("unavailable.noFind"),
    },
    "message.wrap": flips("isWrapped"),
    "message.showHidden": flips("showHidden"),
    "message.stack": flips("isStacked"),
    "project.undo": {
      run: () => void history.undo(),
      reason:
        changes.done.length === 0 ? t("unavailable.nothingToUndo") : undefined,
    },
    "project.redo": {
      run: () => void history.redo(),
      reason:
        changes.undone.length === 0
          ? t("unavailable.nothingToRedo")
          : undefined,
    },
  })

  const openExchange = async (id: ExchangeId) => {
    const place = list.indexOf(id)
    if (place !== null) {
      open(place)
      tableRef.current?.scrollTo(place, "center")
      return
    }
    try {
      const { row } = await source.get(id, new AbortController().signal)
      setSelection(
        selectOnly({
          ...row,
          context: {
            number: null,
            source: null,
            identity: null,
            in_scope: null,
          },
        })
      )
    } catch (error) {
      toast.error(t("inspector.failedTitle"), {
        description: error instanceof Error ? error.message : String(error),
      })
    }
  }

  const close = () => {
    setDialog(null)
    tableRef.current?.focus()
  }
  const [first, second] = rows
  const isEmpty =
    state.status === "ready" && state.count === 0 && !state.isSearching
  const hasNoMatch = isEmpty && query.trim() !== ""
  const capture = useCaptureView(useCapture())

  return (
    <div className="flex size-full min-h-0 flex-col">
      <QueryBar
        key={query}
        ref={queryRef}
        source={source}
        query={query}
        shortcut={shortcutFor("traffic.query")}
        onApply={(next) => {
          setQuery(next)
          if (next === query) void list.reload()
          requestAnimationFrame(() => queryRef.current?.focus())
        }}
      />
      <StatusLine
        state={state}
        selected={rows.length}
        isPaused={isPaused}
        onPausedChange={setIsPaused}
        onShowNew={showNewest}
        onClearSelection={() => setSelection(NO_SELECTION)}
        onRetry={() => void list.reload()}
      />
      <div className="min-h-0 flex-1">
        <Split
          direction="column"
          label={t("workspace.panes", { name: t("area.traffic") })}
          share={55}
          shown={shown}
          onShownChange={setShown}
          first={{
            id: "table",
            title: t("pane.trafficTable"),
            min: 160,
            content:
              state.status === "failed" ? (
                <ErrorState
                  title={t("traffic.failedTitle")}
                  reason={state.error ?? ""}
                  code="traffic.search"
                  isDataSafe
                  onRetry={() => void list.reload()}
                />
              ) : hasNoMatch ? (
                <NoMatchState filters={query} onClear={() => setQuery("")} />
              ) : isEmpty && capture?.phase === "ready" ? (
                <EmptyState
                  title={c("empty.title")}
                  description={
                    capture.proxy
                      ? c("empty.on", { address: capture.proxy.address })
                      : c("empty.off")
                  }
                  action={
                    !capture.proxy && (
                      <CommandButton action="proxy.start" variant="outline" />
                    )
                  }
                />
              ) : (
                <ContextMenu>
                  <ContextMenuTrigger asChild>
                    <div className="size-full" data-pane="trafficTable">
                      <RequestTable
                        traffic={traffic}
                        state={state}
                        activeIndex={activeIndex}
                        tableRef={tableRef}
                        onChoose={choose}
                        onChooseAll={chooseAll}
                        onOpen={() => setShown("inspector")}
                      />
                    </div>
                  </ContextMenuTrigger>
                  <ContextMenuContent className="w-72">
                    {MENU.map((group, index) => (
                      <React.Fragment key={index}>
                        {index > 0 && <ContextMenuSeparator />}
                        {group.map((action) => (
                          <CommandMenuItem
                            key={action}
                            action={action}
                            menu="context"
                          />
                        ))}
                      </React.Fragment>
                    ))}
                  </ContextMenuContent>
                </ContextMenu>
              ),
          }}
          second={{
            id: "inspector",
            title: t("inspector.label"),
            min: 180,
            content: (
              <Inspector
                traffic={traffic}
                row={lastActive}
                revision={state.revision}
                history={history}
                onOpen={(id) => void openExchange(id)}
              />
            ),
          }}
        />
      </div>
      {dialog === "columns" && (
        <ColumnsDialog traffic={traffic} onClose={close} />
      )}
      {dialog === "export" && <ExportDialog rows={rows} onClose={close} />}
      {dialog === "compare" && first && second && (
        <CompareDialog
          source={source}
          first={first}
          second={second}
          onClose={close}
        />
      )}
      {(dialog === "tags" ||
        dialog === "color" ||
        dialog === "comment" ||
        dialog === "pin") && (
        <MarksDialog
          kind={dialog}
          rows={rows}
          traffic={traffic}
          history={history}
          onClose={close}
        />
      )}
    </div>
  )
}

/** Keeps the last row of an exchange while the list no longer has it. */
function useLast(
  row: TrafficRow | undefined,
  active: ExchangeId | null
): TrafficRow | null {
  const [last, setLast] = React.useState<TrafficRow | null>(null)
  if (row && row !== last) setLast(row)
  if (row) return row
  return last?.id === active ? last : null
}

/** Turns row numbers into a selection of exchanges. */
function useRowChoice(traffic: Traffic, state: ListState) {
  const { list, selection, setSelection } = traffic
  /** The row that the keyboard is already on while its data is still loading. */
  const [pending, setPending] = React.useState<number | null>(null)
  const turn = React.useRef(0)
  const { active, anchor } = selection
  const activeIndex = React.useMemo(
    () => (active === null ? null : list.indexOf(active)),
    // The list changes in place, and its revision says when.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [list, active, state.revision]
  )

  const load = async (
    from: number,
    to: number,
    take: (rows: TrafficRow[]) => void
  ) => {
    turn.current += 1
    const mine = turn.current
    const rows = await list.rowsBetween(from, to, MAX_SELECTED)
    if (turn.current !== mine) return
    setPending(null)
    take(rows)
    if (to - from >= MAX_SELECTED) {
      toast.warning(
        t("traffic.selectionLimit", { count: formatCount(MAX_SELECTED) })
      )
    }
  }

  const choose = (index: number, { extend, toggle }: RowChoice) => {
    const start = extend && anchor !== null ? list.indexOf(anchor) : null
    if (start !== null) {
      setPending(index)
      void load(Math.min(start, index), Math.max(start, index), (rows) => {
        const target = rows[index >= start ? rows.length - 1 : 0]
        if (target) setSelection((old) => selectRange(old, rows, target.id))
      })
      return
    }
    const row = list.rowAt(index)
    if (row) {
      turn.current += 1
      setPending(null)
      setSelection((old) => (toggle ? toggleRow(old, row) : selectOnly(row)))
      return
    }
    setPending(index)
    void load(index, index, ([found]) => {
      if (found) setSelection(selectOnly(found))
    })
  }

  return {
    activeIndex: pending ?? activeIndex,
    choose,
    chooseAll: () => {
      void load(0, state.count - 1, (rows) => {
        const target = rows[0]
        if (!target) return
        setSelection((old) => ({
          ...selectRange(old, rows, old.active ?? target.id),
          anchor: target.id,
        }))
      })
    },
    open: (index: number) => choose(index, { extend: false, toggle: false }),
  }
}

function StatusLine({
  state,
  selected,
  isPaused,
  onPausedChange,
  onShowNew,
  onClearSelection,
  onRetry,
}: {
  state: ListState
  selected: number
  isPaused: boolean
  onPausedChange: (isPaused: boolean) => void
  onShowNew: () => void
  onClearSelection: () => void
  onRetry: () => void
}) {
  const { waiting, count, isCountExact } = state
  const notice =
    state.error !== null && state.status === "ready"
      ? t("traffic.loadFailed", { reason: state.error })
      : state.isSearching
        ? t("traffic.searching")
        : state.isIndexing
          ? t("traffic.indexing")
          : state.unreadable > 0
            ? t("traffic.unreadable", { count: formatCount(state.unreadable) })
            : null
  return (
    <div className="flex h-7 shrink-0 items-center gap-2 border-b px-(--pane-padding) text-2xs text-muted-foreground tabular-nums">
      <span className="shrink-0" data-testid="traffic-count">
        {state.status === "ready" &&
          t(isCountExact ? "traffic.count" : "traffic.countMore", {
            count: formatCount(count),
          })}
      </span>
      {selected > 0 && (
        <span className="flex shrink-0 items-center border-l pl-2 text-foreground">
          {selected === 1
            ? t("traffic.selectedOne")
            : t("traffic.selected", { count: formatCount(selected) })}
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={t("traffic.clearSelection")}
            onClick={onClearSelection}
          >
            <XIcon />
          </Button>
        </span>
      )}
      <span role="status" className="flex min-w-0 flex-1 items-center gap-1.5">
        {notice !== null && (
          <>
            {state.isSearching ? (
              <Spinner aria-hidden="true" className="size-3 shrink-0" />
            ) : (
              <WarningIcon
                aria-hidden="true"
                className="size-3 shrink-0 text-warning"
              />
            )}
            <span className="truncate" title={notice}>
              {notice}
            </span>
            {state.error !== null && (
              <Button variant="outline" size="xs" onClick={onRetry}>
                {t("state.retry")}
              </Button>
            )}
          </>
        )}
      </span>
      {waiting !== null && (
        <Button
          size="xs"
          data-testid="new-requests"
          className="shrink-0"
          onClick={onShowNew}
        >
          <ArrowLineUpIcon />
          {t(waiting.isMore ? "traffic.newMore" : "traffic.new", {
            count: formatCount(waiting.count),
          })}
        </Button>
      )}
      <Button
        variant="ghost"
        size="xs"
        className="shrink-0"
        aria-pressed={isPaused}
        title={t("action.traffic.pause")}
        onClick={() => onPausedChange(!isPaused)}
      >
        {isPaused ? <PlayIcon /> : <PauseIcon />}
        {t(isPaused ? "traffic.paused" : "traffic.live")}
      </Button>
    </div>
  )
}
