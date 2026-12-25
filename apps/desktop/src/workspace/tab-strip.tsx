import * as React from "react"
import {
  PlusIcon,
  SquareSplitHorizontalIcon,
  SquareSplitVerticalIcon,
  XIcon,
} from "@phosphor-icons/react"
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "@rawbyte/ui/components/context-menu"
import { cn } from "cn"

import { useActions } from "@/actions/action-context"
import { type ActionId, actionTitle } from "@/actions/actions"
import { CommandButton } from "@/actions/command-button"
import { AREA_ICONS, areaTitle } from "@/areas/areas"
import { t } from "@/messages"

import type { Pane, Tab } from "./layout"

/** The type of a dragged tab. A tab from another app or a file never has it. */
export const TAB_DATA = "application/x-rawbyte-tab"

const TAB_ACTIONS: readonly ActionId[] = [
  "tabs.close",
  "tabs.splitRight",
  "tabs.splitDown",
  "tabs.moveToNextPane",
]

/** The open tabs of one pane, and the controls to add and split. */
export function TabStrip({
  pane,
  isFocused,
  panelId,
  onActivate,
  onClose,
  onDropTab,
  onDragChange,
}: {
  pane: Pane
  isFocused: boolean
  /** The id of the element that shows the active tab. */
  panelId: string
  onActivate: (tabId: string) => void
  onClose: (tabId: string) => void
  onDropTab: (tabId: string, before: string | null) => void
  onDragChange: (isDragging: boolean) => void
}) {
  const acceptTab = (event: React.DragEvent) => {
    if (event.dataTransfer.types.includes(TAB_DATA)) event.preventDefault()
  }
  const dropBefore = (before: string | null) => (event: React.DragEvent) => {
    const tabId = event.dataTransfer.getData(TAB_DATA)
    if (tabId === "") return
    event.preventDefault()
    event.stopPropagation()
    onDropTab(tabId, before)
  }

  return (
    <div className="flex h-9 shrink-0 border-b bg-sidebar">
      <div
        role="tablist"
        aria-label={t("workspace.tabs")}
        className="no-scrollbar flex min-w-0 overflow-x-auto"
        onWheel={(event) => {
          // The strip has no visible scrollbar, and most mice have no sideways wheel.
          event.currentTarget.scrollLeft += event.deltaY
        }}
        onDragOver={acceptTab}
        onDrop={dropBefore(null)}
      >
        {pane.tabs.map((tab) => (
          <TabItem
            key={tab.id}
            tab={tab}
            isActive={tab.id === pane.activeTab}
            isFocused={isFocused}
            panelId={panelId}
            onActivate={onActivate}
            onClose={onClose}
            onDragChange={onDragChange}
            onDragOver={acceptTab}
            onDrop={dropBefore(tab.id)}
          />
        ))}
      </div>
      <div
        className="flex shrink-0 grow items-center gap-0.5 pr-1 pl-1"
        onDragOver={acceptTab}
        onDrop={dropBefore(null)}
      >
        <CommandButton action="tabs.new" variant="ghost" size="icon-sm">
          <PlusIcon />
        </CommandButton>
        {isFocused && (
          <span className="ml-auto flex gap-0.5">
            <CommandButton
              action="tabs.splitRight"
              variant="ghost"
              size="icon-sm"
            >
              <SquareSplitHorizontalIcon />
            </CommandButton>
            <CommandButton
              action="tabs.splitDown"
              variant="ghost"
              size="icon-sm"
            >
              <SquareSplitVerticalIcon />
            </CommandButton>
          </span>
        )}
      </div>
    </div>
  )
}

function TabItem({
  tab,
  isActive,
  isFocused,
  panelId,
  onActivate,
  onClose,
  onDragChange,
  ...dropTarget
}: {
  tab: Tab
  isActive: boolean
  isFocused: boolean
  panelId: string
  onActivate: (tabId: string) => void
  onClose: (tabId: string) => void
  onDragChange: (isDragging: boolean) => void
} & Pick<React.ComponentProps<"div">, "onDragOver" | "onDrop">) {
  const { run, reasonFor } = useActions()
  const ref = React.useRef<HTMLDivElement>(null)
  const AreaIcon = AREA_ICONS[tab.area]
  const name = t(areaTitle(tab.area))

  React.useEffect(() => {
    const element = ref.current
    if (!isActive || !element?.parentElement) return
    const observer = new ResizeObserver(() =>
      element.scrollIntoView({ block: "nearest", inline: "nearest" })
    )
    observer.observe(element.parentElement)
    return () => observer.disconnect()
  }, [isActive])

  const moveFocus = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const { currentTarget: element, key } = event
    if (key === "Enter" || key === " ") {
      event.preventDefault()
      onActivate(tab.id)
      return
    }
    if (key === "Delete") {
      event.preventDefault()
      onClose(tab.id)
      return
    }
    const target =
      key === "ArrowRight"
        ? element.nextElementSibling
        : key === "ArrowLeft"
          ? element.previousElementSibling
          : key === "Home"
            ? element.parentElement?.firstElementChild
            : key === "End"
              ? element.parentElement?.lastElementChild
              : null
    if (target instanceof HTMLElement) {
      event.preventDefault()
      target.focus()
    }
  }

  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <div
          ref={ref}
          id={`${tab.id}-label`}
          role="tab"
          tabIndex={isActive ? 0 : -1}
          aria-selected={isActive}
          aria-controls={isActive ? panelId : undefined}
          draggable
          className={cn(
            "group/tab relative flex h-full max-w-48 min-w-24 shrink-0 cursor-default items-center gap-2 border-r pr-1 pl-3 text-xs outline-none select-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset",
            isActive
              ? "bg-background text-foreground after:absolute after:inset-x-0 after:-bottom-px after:h-px after:bg-background"
              : "text-muted-foreground hover:text-foreground",
            isActive &&
              isFocused &&
              "before:absolute before:inset-x-0 before:top-0 before:h-0.5 before:bg-link"
          )}
          onKeyDown={moveFocus}
          onMouseDown={(event) => {
            if (event.button === 0) onActivate(tab.id)
            // Stops the scroll wheel mode that a middle click would start.
            if (event.button === 1) event.preventDefault()
          }}
          onAuxClick={(event) => {
            if (event.button === 1) onClose(tab.id)
          }}
          onContextMenu={() => onActivate(tab.id)}
          onDragStart={(event) => {
            event.dataTransfer.setData(TAB_DATA, tab.id)
            event.dataTransfer.effectAllowed = "move"
            onDragChange(true)
          }}
          onDragEnd={() => onDragChange(false)}
          {...dropTarget}
        >
          <AreaIcon className="size-3.5 shrink-0" />
          <span className="flex-1 truncate">{name}</span>
          {/* Keyboard users close with Delete or the shortcut, so this stays out of the tab order. */}
          <span
            aria-hidden="true"
            title={t("workspace.closeTab", { name })}
            className={cn(
              "flex size-5 shrink-0 items-center justify-center hover:bg-accent hover:text-accent-foreground",
              !isActive && "opacity-0 group-hover/tab:opacity-100"
            )}
            onMouseDown={(event) => event.stopPropagation()}
            onClick={() => onClose(tab.id)}
          >
            <XIcon className="size-3" />
          </span>
        </div>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-64">
        {TAB_ACTIONS.map((action) => {
          const reason = reasonFor(action)
          return (
            <ContextMenuItem
              key={action}
              aria-disabled={reason !== undefined || undefined}
              onSelect={(event) => {
                if (reason === undefined) run(action)
                else event.preventDefault()
              }}
            >
              <span className="flex flex-col">
                <span className={reason && "text-muted-foreground"}>
                  {t(actionTitle(action))}
                </span>
                {reason && (
                  <span className="text-2xs text-muted-foreground">
                    {reason}
                  </span>
                )}
              </span>
            </ContextMenuItem>
          )
        })}
      </ContextMenuContent>
    </ContextMenu>
  )
}
