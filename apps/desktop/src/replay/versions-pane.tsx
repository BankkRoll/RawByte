import * as React from "react"
import {
  ArrowLineDownIcon,
  CaretDownIcon,
  CaretRightIcon,
  DotsThreeIcon,
  GitBranchIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Badge } from "@rawbyte/ui/components/badge"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"
import { toast } from "sonner"

import { t } from "@/messages"
import { r } from "@/messages/replay"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { Status } from "@/traffic/cells"
import { formatCount, formatMoment, formatTime } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"

import { answerOf, changeText, isBlockedAtEnd, resultText } from "./names"
import { RenameField } from "./rename-field"
import { useTabState } from "./replay-context"
import type { Version, VersionId } from "./source"
import type { TabWork } from "./tab-work"
import { branchName, rowsOf, type VersionRow } from "./version-tree"

const ROW_HEIGHT = 44
const INDENT = 12
/** Deeper branches are drawn at the same place, because their name says where they belong. */
const MOST_INDENTS = 6

/** What can be done with a version. */
export type VersionActions = {
  onShow: (id: VersionId) => void
  onRestore: (id: VersionId) => void
  onComparePrevious: (version: Version) => void
}

/** Every send of a request, with the branches that begin at each one. */
export function VersionsPane({
  work,
  marked,
  onMark,
  ...actions
}: VersionActions & {
  work: TabWork
  /** Versions that were chosen for a comparison. */
  marked: readonly VersionId[]
  onMark: (id: VersionId) => void
}) {
  const state = useTabState(work)
  const { versions, branches, versionsError, hasAllVersions, shown, base } =
    state
  const [collapsed, setCollapsed] = React.useState<ReadonlySet<VersionId>>(
    new Set()
  )
  const [focused, setFocused] = React.useState<VersionId | null>(null)
  const [renamed, setRenamed] = React.useState<{
    id: VersionId
    what: "version" | "branch"
  } | null>(null)
  const rows = React.useMemo(
    () => rowsOf(versions, collapsed),
    [versions, collapsed]
  )
  const [ref, list] = useVirtualRows({
    count: rows.length,
    rowHeight: ROW_HEIGHT,
  })
  const id = React.useId()

  const openId = shown?.id ?? base
  const wanted = focused ?? openId
  const found = rows.findIndex(({ version }) => version.id === wanted)
  const at = found < 0 ? rows.length - 1 : found

  // The version that was just sent has to be in view, wherever the list stood before.
  const showOpen = React.useEffectEvent(() => {
    const place = rows.findIndex(({ version }) => version.id === openId)
    if (place >= 0) list.scrollTo(place)
  })
  React.useEffect(() => showOpen(), [openId, hasAllVersions])

  if (versions.length === 0) {
    if (versionsError !== null) {
      return (
        <ErrorState
          title={r("versions.failed")}
          reason={inert(versionsError)}
          code="replay.versions"
          isDataSafe
          onRetry={() => void work.readVersions()}
        />
      )
    }
    if (!hasAllVersions) return <LoadingState name={r("versions.loading")} />
    return <EmptyState description={t("empty.replayVersions")} />
  }

  const goTo = (place: number) => {
    const row = rows[Math.min(rows.length - 1, Math.max(0, place))]
    if (!row) return
    setFocused(row.version.id)
    list.scrollTo(rows.indexOf(row))
  }
  const toggle = (version: VersionId) =>
    setCollapsed((old) => {
      const next = new Set(old)
      if (!next.delete(version)) next.add(version)
      return next
    })
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.target !== event.currentTarget) return
    const row = rows[at]
    if (!row) return
    const { version } = row
    if (event.key === "ArrowDown") goTo(at + 1)
    else if (event.key === "ArrowUp") goTo(at - 1)
    else if (event.key === "Home") goTo(0)
    else if (event.key === "End") goTo(rows.length - 1)
    else if (event.key === "PageDown") goTo(at + list.pageRows())
    else if (event.key === "PageUp") goTo(at - list.pageRows())
    else if (event.key === "Enter") actions.onShow(version.id)
    else if (event.key === " ") onMark(version.id)
    else if (event.key === "F2") setRenamed({ id: version.id, what: "version" })
    else if (event.key === "ArrowRight") {
      if (row.branches === 0) return
      if (row.isCollapsed) toggle(version.id)
      else goTo(at + 1)
    } else if (event.key === "ArrowLeft") {
      if (row.branches > 0 && !row.isCollapsed) toggle(version.id)
      else goTo(rows.findIndex((one) => one.version.id === version.parent))
    } else return
    event.preventDefault()
  }
  const rename = (name: string | null) => {
    const target = renamed
    setRenamed(null)
    ref.current?.focus({ preventScroll: true })
    if (target === null || name === null) return
    const version = versions.find((one) => one.id === target.id)
    if (!version || (target.what === "branch" && name === "")) return
    const change =
      target.what === "version"
        ? work.nameVersion(target.id, name === "" ? null : name)
        : work.nameBranch(version.branch, name)
    change.catch((error: unknown) =>
      toast.error(r("list.changeFailed"), {
        description: inert(
          error instanceof Error ? error.message : String(error)
        ),
      })
    )
  }

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex h-8 shrink-0 items-center gap-1 border-b pr-1 pl-2 text-2xs text-muted-foreground">
        <span className="min-w-0 flex-1 truncate tabular-nums">
          {r("versions.count", { count: formatCount(versions.length) })}
        </span>
        <ActionButton
          label={r("versions.newest")}
          variant="ghost"
          size="icon-sm"
          onClick={() => {
            const last = versions.at(-1)
            if (last) {
              goTo(rows.findIndex(({ version }) => version.id === last.id))
            }
          }}
        >
          <ArrowLineDownIcon />
        </ActionButton>
      </div>
      {versionsError !== null && (
        <Notice isWarning>
          {r("versions.partly", { reason: inert(versionsError) })}
        </Notice>
      )}
      <div
        ref={ref}
        role="tree"
        tabIndex={0}
        aria-label={r("versions.label")}
        aria-multiselectable="true"
        aria-activedescendant={rows[at] ? `${id}-${at}` : undefined}
        className="group/tree relative min-h-0 flex-1 overflow-y-auto overscroll-contain outline-none"
        onScroll={list.onScroll}
        onKeyDown={onKeyDown}
      >
        <div role="none" className="relative" style={{ height: list.height }}>
          {rows.slice(list.first, list.end).map((row, offset) => {
            const place = list.first + offset
            const { version } = row
            return (
              <Row
                key={version.id}
                id={`${id}-${place}`}
                top={list.topOf(place)}
                row={row}
                branch={branchName(branches, version.branch)}
                isOpen={version.id === openId}
                isBase={version.id === base}
                isFocused={place === at}
                isMarked={marked.includes(version.id)}
                renamed={renamed?.id === version.id ? renamed.what : null}
                onRename={(what) => setRenamed({ id: version.id, what })}
                onRenamed={rename}
                onToggle={() => toggle(version.id)}
                onMark={() => onMark(version.id)}
                onFocus={() => setFocused(version.id)}
                actions={actions}
              />
            )
          })}
        </div>
      </div>
    </div>
  )
}

function Row({
  id,
  top,
  row,
  branch,
  isOpen,
  isBase,
  isFocused,
  isMarked,
  renamed,
  onRename,
  onRenamed,
  onToggle,
  onMark,
  onFocus,
  actions,
}: {
  id: string
  top: number
  row: VersionRow
  branch: string
  isOpen: boolean
  isBase: boolean
  isFocused: boolean
  isMarked: boolean
  renamed: "version" | "branch" | null
  onRename: (what: "version" | "branch") => void
  onRenamed: (name: string | null) => void
  onToggle: () => void
  onMark: () => void
  onFocus: () => void
  actions: VersionActions
}) {
  const { version, depth, startsBranch, branches, isCollapsed } = row
  const { number, name, at } = version
  const status =
    version.outcome === "answered" ? (answerOf(version)?.status ?? null) : null
  const isBlocked = isBlockedAtEnd(version)
  const change = changeText(version)
  const wantsRename = React.useRef<"version" | "branch" | null>(null)
  const time = formatTime(at).slice(0, 8)
  // The label begins with what is on screen, so that people who speak to the app can name it.
  const label = [
    r("response.version", { number }),
    inert(name ?? change, 100),
    time,
    startsBranch && inert(branch, 100),
    isMarked && r("versions.marked"),
    resultText(version),
  ]
    .filter((part) => part !== false)
    .join(" ")
  return (
    <div
      id={id}
      role="treeitem"
      aria-label={[
        label,
        name !== null && change,
        r("versions.inBranch", { name: inert(branch, 100) }),
        formatMoment(at),
        isBase && r("versions.current"),
      ]
        .filter((part) => part !== false)
        .join(", ")}
      aria-level={depth + 1}
      aria-posinset={row.place}
      aria-setsize={row.count}
      aria-selected={isOpen}
      aria-expanded={branches > 0 ? !isCollapsed : undefined}
      data-version={number}
      data-marked={isMarked || undefined}
      style={{
        top,
        height: ROW_HEIGHT,
        paddingLeft: 4 + Math.min(depth, MOST_INDENTS) * INDENT,
      }}
      className={cn(
        "absolute inset-x-0 flex items-center gap-1 border-b pr-1",
        isOpen && "bg-accent",
        isMarked && "border-l-2 border-l-info",
        isFocused &&
          "group-focus-visible/tree:outline-2 group-focus-visible/tree:-outline-offset-2 group-focus-visible/tree:outline-ring"
      )}
      onClick={(event) => {
        onFocus()
        if (event.ctrlKey || event.metaKey) onMark()
        else actions.onShow(version.id)
      }}
    >
      {branches > 0 ? (
        <Button
          variant="ghost"
          size="icon-sm"
          tabIndex={-1}
          aria-label={r(isCollapsed ? "versions.expand" : "versions.collapse")}
          onClick={(event) => {
            event.stopPropagation()
            onToggle()
          }}
        >
          {isCollapsed ? <CaretRightIcon /> : <CaretDownIcon />}
        </Button>
      ) : (
        <span className="w-6 shrink-0" />
      )}
      {renamed ? (
        <RenameField
          label={
            renamed === "version"
              ? r("versions.nameLabel", { number })
              : r("versions.branchLabel", { name: inert(branch, 100) })
          }
          value={renamed === "version" ? (name ?? "") : branch}
          onDone={onRenamed}
        />
      ) : (
        <span aria-hidden="true" className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            <span className="shrink-0 tabular-nums">{number}</span>{" "}
            <UntrustedText
              text={name ?? change}
              limit={100}
              hasTitle
              className={cn("min-w-0 truncate", name !== null && "font-medium")}
            />
            {isBase && (
              <span
                title={r("versions.current")}
                className="size-1.5 shrink-0 bg-primary"
              />
            )}
          </span>{" "}
          <span className="flex min-w-0 items-center gap-2 text-2xs text-muted-foreground">
            <span className="shrink-0 tabular-nums">{time}</span>{" "}
            {startsBranch && (
              <span className="flex min-w-0 items-center gap-1">
                <GitBranchIcon className="size-3 shrink-0" />
                <UntrustedText text={branch} limit={100} className="truncate" />
              </span>
            )}{" "}
            {isMarked && (
              <Badge variant="outline" className="h-4 shrink-0 px-1">
                {r("versions.marked")}
              </Badge>
            )}
          </span>
        </span>
      )}{" "}
      <span aria-hidden="true" className="shrink-0 text-2xs">
        {status !== null && !isBlocked ? (
          <Status status={status} />
        ) : (
          <span className="text-destructive">{resultText(version)}</span>
        )}
      </span>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            tabIndex={isFocused ? 0 : -1}
            aria-label={r("versions.menu", { number })}
            onClick={(event) => event.stopPropagation()}
          >
            <DotsThreeIcon weight="bold" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="w-64"
          onClick={(event) => event.stopPropagation()}
          onCloseAutoFocus={(event) => {
            const what = wantsRename.current
            if (what === null) return
            // The focus belongs to the field that this opens, not to the button of the menu.
            event.preventDefault()
            wantsRename.current = null
            onRename(what)
          }}
        >
          <DropdownMenuItem onSelect={() => actions.onRestore(version.id)}>
            {r("versions.restore")}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem
            onSelect={() => {
              wantsRename.current = "version"
            }}
          >
            {r("versions.name")}
          </DropdownMenuItem>
          <DropdownMenuItem
            onSelect={() => {
              wantsRename.current = "branch"
            }}
          >
            {r("versions.branchName")}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={onMark}>
            {r(isMarked ? "versions.unmark" : "versions.mark")}
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={version.parent === null}
            onSelect={() => actions.onComparePrevious(version)}
          >
            {r("versions.comparePrevious")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}
