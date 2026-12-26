import * as React from "react"
import {
  DotsThreeIcon,
  FolderPlusIcon,
  PaperPlaneRightIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"
import { toast } from "sonner"

import { CommandButton } from "@/actions/command-button"
import { t } from "@/messages"
import { r } from "@/messages/replay"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { Method } from "@/traffic/cells"
import { MARK_COLORS, MARK_FILLS, type MarkColor } from "@/traffic/marks"

import { tabName } from "./names"
import { RenameField } from "./rename-field"
import { useReplayState } from "./replay-context"
import type { Group, GroupId, Tab, TabId } from "./source"
import { type ReplayStore, tabsOf } from "./store"

const NONE = "none"

const attempt = (work: Promise<unknown>) =>
  void work.catch((error: unknown) =>
    toast.error(r("list.changeFailed"), {
      description: inert(
        error instanceof Error ? error.message : String(error)
      ),
    })
  )

/** Every open request in its group. */
export function TabsPane({
  store,
  onOpened,
}: {
  store: ReplayStore
  /** Hears that a person opened a request or group, so that it can come into view. */
  onOpened: () => void
}) {
  const { status, error, groups, tabs, active } = useReplayState(store)
  const [renamed, setRenamed] = React.useState<TabId | GroupId | "new" | null>(
    null
  )
  const [news, setNews] = React.useState("")
  const listRef = React.useRef<HTMLDivElement>(null)

  if (status === "failed") {
    return (
      <ErrorState
        title={r("list.failed")}
        reason={inert(error ?? "")}
        code="replay.list"
        isDataSafe
        onRetry={() => void store.load()}
      />
    )
  }
  if (status === "loading") return <LoadingState name={r("list.loading")} />

  const focusOn = (id: string) =>
    requestAnimationFrame(() =>
      listRef.current
        ?.querySelector<HTMLElement>(`[data-item="${id}"]`)
        ?.focus()
    )
  const move = (tab: Tab, step: -1 | 1) => {
    const peers = tabsOf(tabs, tab.group)
    const place = peers.indexOf(tab)
    const to = place + step
    if (to < 0 || to >= peers.length) return
    const before = step < 0 ? peers[to] : peers[to + 1]
    attempt(
      store.moveTab(tab.id, tab.group, before?.id ?? null).then(() => {
        setNews(
          r("list.moved", {
            name: tabName(tab),
            place: to + 1,
            count: peers.length,
          })
        )
        focusOn(tab.id)
      })
    )
  }
  const close = (tab: Tab) =>
    attempt(
      store.close(tab.id).then(() => {
        const { active: next } = store.get()
        if (next) focusOn(next.id)
        toast(r("list.closed", { name: tabName(tab) }), {
          action: {
            label: r("list.reopen"),
            onClick: () => attempt(store.reopen(tab.id)),
          },
        })
      })
    )
  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.altKey || !["ArrowDown", "ArrowUp"].includes(event.key)) return
    const items = [
      ...(listRef.current?.querySelectorAll<HTMLElement>("[data-item]") ?? []),
    ]
    const at = items.findIndex((item) => item === document.activeElement)
    if (at < 0) return
    items[at + (event.key === "ArrowDown" ? 1 : -1)]?.focus()
    event.preventDefault()
  }

  const itemOf = (tab: Tab) => (
    <TabItem
      key={tab.id}
      tab={tab}
      groups={groups}
      isActive={active?.kind === "tab" && active.id === tab.id}
      isRenamed={renamed === tab.id}
      isFirst={tabsOf(tabs, tab.group)[0] === tab}
      isLast={tabsOf(tabs, tab.group).at(-1) === tab}
      onOpen={() => {
        store.open(tab.id)
        onOpened()
      }}
      onRename={() => setRenamed(tab.id)}
      onRenamed={(name) => {
        setRenamed(null)
        focusOn(tab.id)
        if (name !== null) {
          attempt(store.changeTab(tab.id, { name: name === "" ? null : name }))
        }
      }}
      onDuplicate={() =>
        attempt(store.create({ kind: "tab", id: tab.id }, tab.group))
      }
      onColor={(color) => attempt(store.changeTab(tab.id, { color }))}
      onMove={(step) => move(tab, step)}
      onMoveTo={(group) => {
        attempt(store.moveTab(tab.id, group, null).then(() => focusOn(tab.id)))
      }}
      onClose={() => close(tab)}
    />
  )

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex h-8 shrink-0 items-center justify-end border-b px-1">
        <ActionButton
          label={r("list.newGroup")}
          variant="ghost"
          size="icon-sm"
          onClick={() => setRenamed("new")}
        >
          <FolderPlusIcon />
        </ActionButton>
      </div>
      <p role="status" className="sr-only">
        {news}
      </p>
      <div
        ref={listRef}
        role="group"
        aria-label={r("list.label")}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
        onKeyDown={onKeyDown}
      >
        {tabs.length === 0 && groups.length === 0 && renamed !== "new" && (
          <EmptyState
            description={t("empty.replayTabs")}
            action={<CommandButton action="replay.new" variant="outline" />}
          />
        )}
        {renamed === "new" && (
          <div className="flex p-1">
            <RenameField
              label={r("list.groupName")}
              value=""
              onDone={(name) => {
                setRenamed(null)
                if (name) attempt(store.createGroup(name, null))
              }}
            />
          </div>
        )}
        <ul>{tabsOf(tabs, null).map(itemOf)}</ul>
        {groups.map((group) => (
          <section key={group.id} aria-label={inert(group.name, 100)}>
            <GroupHead
              group={group}
              isActive={active?.kind === "group" && active.id === group.id}
              isRenamed={renamed === group.id}
              onOpen={() => {
                store.openGroup(group.id)
                onOpened()
              }}
              onRename={() => setRenamed(group.id)}
              onRenamed={(name) => {
                setRenamed(null)
                focusOn(group.id)
                if (name) attempt(store.changeGroup(group.id, { name }))
              }}
              onColor={(color) =>
                attempt(store.changeGroup(group.id, { color }))
              }
              onRemove={() => attempt(store.removeGroup(group.id))}
            />
            <ul>
              {tabsOf(tabs, group.id).map(itemOf)}
              {tabsOf(tabs, group.id).length === 0 && (
                <li className="px-3 py-1 text-2xs text-muted-foreground">
                  {r("list.empty")}
                </li>
              )}
            </ul>
          </section>
        ))}
      </div>
    </div>
  )
}

function ColorMark({ color }: { color: MarkColor | null }) {
  return (
    <span
      aria-hidden="true"
      className={cn("w-0.5 shrink-0 self-stretch", color && MARK_FILLS[color])}
    />
  )
}

const colorName = (color: MarkColor | null) =>
  color === null ? "" : `, ${r(`color.${color}`)}`

function ColorMenu({
  color,
  onColor,
}: {
  color: MarkColor | null
  onColor: (color: MarkColor | null) => void
}) {
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger>{r("list.color")}</DropdownMenuSubTrigger>
      <DropdownMenuSubContent>
        <DropdownMenuRadioGroup
          value={color ?? NONE}
          onValueChange={(value) =>
            onColor(MARK_COLORS.find((known) => known === value) ?? null)
          }
        >
          <DropdownMenuRadioItem value={NONE}>
            {r("list.noColor")}
          </DropdownMenuRadioItem>
          {MARK_COLORS.map((known) => (
            <DropdownMenuRadioItem key={known} value={known}>
              <span
                aria-hidden="true"
                className={cn("size-2", MARK_FILLS[known])}
              />
              {r(`color.${known}`)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  )
}

function MenuButton({
  name,
  onRename,
  children,
}: {
  name: string
  onRename: () => void
  children: React.ReactNode
}) {
  const wantsRename = React.useRef(false)
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={r("list.menu", { name })}
        >
          <DotsThreeIcon weight="bold" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="w-56"
        onCloseAutoFocus={(event) => {
          if (!wantsRename.current) return
          // The focus belongs to the field that this opens, not to the button of the menu.
          event.preventDefault()
          wantsRename.current = false
          onRename()
        }}
      >
        <DropdownMenuItem
          onSelect={() => {
            wantsRename.current = true
          }}
        >
          {r("list.rename")}
        </DropdownMenuItem>
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function TabItem({
  tab,
  groups,
  isActive,
  isRenamed,
  isFirst,
  isLast,
  onOpen,
  onRename,
  onRenamed,
  onDuplicate,
  onColor,
  onMove,
  onMoveTo,
  onClose,
}: {
  tab: Tab
  groups: readonly Group[]
  isActive: boolean
  isRenamed: boolean
  isFirst: boolean
  isLast: boolean
  onOpen: () => void
  onRename: () => void
  onRenamed: (name: string | null) => void
  onDuplicate: () => void
  onColor: (color: MarkColor | null) => void
  onMove: (step: -1 | 1) => void
  onMoveTo: (group: GroupId | null) => void
  onClose: () => void
}) {
  const name = tabName(tab)
  const shown =
    tab.name ?? (tab.path === "" ? r("list.unnamed") : `${tab.host}${tab.path}`)
  return (
    <li
      className={cn(
        "flex min-h-(--row-height) items-center gap-1 pr-1",
        tab.group !== null && "pl-3",
        isActive && "bg-accent"
      )}
    >
      <ColorMark color={tab.color} />
      {isRenamed ? (
        <RenameField
          label={r("list.renameLabel", { name })}
          value={tab.name ?? ""}
          onDone={onRenamed}
        />
      ) : (
        <button
          type="button"
          data-item={tab.id}
          aria-current={isActive || undefined}
          aria-label={`${inert(tab.method, 40)} ${inert(shown, 200)}, ${inert(tab.host, 100)}${colorName(tab.color)}`}
          className="flex min-w-0 flex-1 items-center gap-2 self-stretch px-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
          onClick={onOpen}
          onKeyDown={(event) => {
            if (event.key === "F2") onRename()
            else if (event.altKey && event.key === "ArrowUp") onMove(-1)
            else if (event.altKey && event.key === "ArrowDown") onMove(1)
            else return
            event.preventDefault()
            event.stopPropagation()
          }}
        >
          <span className="max-w-16 shrink-0 truncate text-2xs">
            <Method method={tab.method} />
          </span>{" "}
          <UntrustedText
            text={shown}
            limit={200}
            hasTitle
            className="min-w-0 truncate"
          />
        </button>
      )}
      <MenuButton name={name} onRename={onRename}>
        <DropdownMenuItem onSelect={onDuplicate}>
          {r("list.duplicate")}
        </DropdownMenuItem>
        <ColorMenu color={tab.color} onColor={onColor} />
        <DropdownMenuSeparator />
        <DropdownMenuItem disabled={isFirst} onSelect={() => onMove(-1)}>
          {r("list.moveUp")}
        </DropdownMenuItem>
        <DropdownMenuItem disabled={isLast} onSelect={() => onMove(1)}>
          {r("list.moveDown")}
        </DropdownMenuItem>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger disabled={groups.length === 0}>
            {r("list.moveTo")}
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent>
            <DropdownMenuItem
              disabled={tab.group === null}
              onSelect={() => onMoveTo(null)}
            >
              {r("list.ungrouped")}
            </DropdownMenuItem>
            {groups.map((group) => (
              <DropdownMenuItem
                key={group.id}
                disabled={tab.group === group.id}
                onSelect={() => onMoveTo(group.id)}
              >
                {inert(group.name, 60)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={onClose}>
          {r("list.close")}
        </DropdownMenuItem>
      </MenuButton>
    </li>
  )
}

function GroupHead({
  group,
  isActive,
  isRenamed,
  onOpen,
  onRename,
  onRenamed,
  onColor,
  onRemove,
}: {
  group: Group
  isActive: boolean
  isRenamed: boolean
  onOpen: () => void
  onRename: () => void
  onRenamed: (name: string | null) => void
  onColor: (color: MarkColor | null) => void
  onRemove: () => void
}) {
  const name = inert(group.name, 100)
  return (
    <div
      className={cn(
        "flex min-h-(--row-height) items-center gap-1 border-t pr-1",
        isActive && "bg-accent"
      )}
    >
      <ColorMark color={group.color} />
      {isRenamed ? (
        <RenameField
          label={r("list.groupName")}
          value={group.name}
          onDone={onRenamed}
        />
      ) : (
        <button
          type="button"
          data-item={group.id}
          aria-current={isActive || undefined}
          aria-label={`${r("list.openGroup", { name })}${colorName(group.color)}`}
          className="flex min-w-0 flex-1 items-center gap-2 self-stretch px-1 text-left font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
          onClick={onOpen}
          onKeyDown={(event) => {
            if (event.key !== "F2") return
            event.preventDefault()
            onRename()
          }}
        >
          <UntrustedText
            text={group.name}
            limit={100}
            className="min-w-0 flex-1 truncate"
          />
          <PaperPlaneRightIcon
            aria-hidden="true"
            className="size-3 shrink-0 text-muted-foreground"
          />
        </button>
      )}
      <MenuButton name={name} onRename={onRename}>
        <ColorMenu color={group.color} onColor={onColor} />
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={onRemove}>
          {r("list.removeGroup")}
        </DropdownMenuItem>
      </MenuButton>
    </div>
  )
}
