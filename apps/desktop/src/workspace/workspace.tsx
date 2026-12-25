import * as React from "react"
import { CaretRightIcon } from "@phosphor-icons/react"
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@rawbyte/ui/components/resizable"
import { cn } from "cn"

import { useActions } from "@/actions/action-context"
import { CommandButton } from "@/actions/command-button"
import { AgentPane } from "@/agent/agent-pane"
import { AreaView } from "@/areas/area-view"
import type { ViewId } from "@/areas/layouts"
import { useElementSize } from "@/frame/use-element-size"
import { t } from "@/messages"
import type { SettingsGroup } from "@/settings/groups"
import { EmptyState, LoadingState } from "@/states/screen-states"

import { dropPlaceAt } from "./drop-place"
import {
  activePaneOf,
  activateTab,
  activeTabOf,
  closeTab,
  type DropPlace,
  focusPane,
  gridOf,
  type Layout,
  type LayoutNode,
  moveTab,
  type Pane,
  panesOf,
  setView,
} from "./layout"
import { TAB_DATA, TabStrip } from "./tab-strip"

const SettingsView = React.lazy(() => import("@/settings/settings-view"))

/** The least useful size of a workspace pane, in CSS pixels. */
const MIN_PANE = { width: 280, height: 200 } as const

type WorkspaceProps = {
  layout: Layout
  onChange: (change: (layout: Layout) => Layout) => void
  settingsGroup: SettingsGroup
  onSettingsGroupChange: (group: SettingsGroup) => void
}

type PaneProps = WorkspaceProps & {
  isDragging: boolean
  onDragChange: (isDragging: boolean) => void
}

/** The tabs and split panes in the center of the window. */
export function Workspace(props: WorkspaceProps) {
  const { layout, onChange } = props
  const [ref, size] = useElementSize<HTMLElement>()
  const [isDragging, setIsDragging] = React.useState(false)
  const { columns, rows } = gridOf(layout.root)
  const panes = panesOf(layout.root)
  const active = activePaneOf(layout)
  const paneProps = { ...props, isDragging, onDragChange: setIsDragging }
  const showsAll =
    size !== null &&
    size.width >= columns * MIN_PANE.width &&
    size.height >= rows * MIN_PANE.height

  return (
    <main
      ref={ref}
      id="workspace"
      tabIndex={-1}
      aria-label={t("workspace.label")}
      className="flex size-full min-h-0 min-w-0 flex-col overflow-hidden outline-none"
    >
      {size !== null && (showsAll || panes.length === 1) && (
        <NodeView node={layout.root} {...paneProps} />
      )}
      {size !== null && !showsAll && panes.length > 1 && (
        <>
          <div className="flex h-7 shrink-0 items-center gap-2 border-b bg-sidebar pr-1 pl-3 text-2xs text-muted-foreground">
            <span className="flex-1">
              {t("workspace.pane", {
                index: panes.indexOf(active) + 1,
                count: panes.length,
              })}
            </span>
            <CommandButton
              action="tabs.nextPane"
              variant="ghost"
              size="icon-xs"
            >
              <CaretRightIcon />
            </CommandButton>
          </div>
          <PaneFrame
            key={active.id}
            pane={active}
            {...paneProps}
            onChange={onChange}
          />
        </>
      )}
    </main>
  )
}

function NodeView({ node, ...props }: { node: LayoutNode } & PaneProps) {
  if (node.kind === "pane") return <PaneFrame pane={node} {...props} />
  const isRow = node.direction === "row"
  return (
    <ResizablePanelGroup
      // The group reads its sizes once, so it starts again when a pane joins or leaves.
      key={node.children.map(({ id }) => id).join()}
      orientation={isRow ? "horizontal" : "vertical"}
      resizeTargetMinimumSize={{ fine: 9, coarse: 24 }}
    >
      {node.children.map((child, index) => {
        const { columns, rows } = gridOf(child)
        return (
          <React.Fragment key={child.id}>
            {index > 0 && (
              <ResizableHandle aria-label={t("workspace.divider")} />
            )}
            <ResizablePanel
              minSize={
                isRow
                  ? columns * MIN_PANE.width - 1
                  : rows * MIN_PANE.height - 1
              }
            >
              <NodeView node={child} {...props} />
            </ResizablePanel>
          </React.Fragment>
        )
      })}
    </ResizablePanelGroup>
  )
}

function PaneFrame({
  pane,
  layout,
  onChange,
  settingsGroup,
  onSettingsGroupChange,
  isDragging,
  onDragChange,
}: { pane: Pane } & PaneProps) {
  const { run, shortcutFor } = useActions()
  const [place, setPlace] = React.useState<DropPlace | null>(null)
  const panelId = `${pane.id}-content`
  const tab = activeTabOf(pane)
  const isOnly = layout.root === pane

  const placeOf = (event: React.DragEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    return dropPlaceAt(
      (event.clientX - box.left) / box.width,
      (event.clientY - box.top) / box.height
    )
  }

  return (
    <div
      className="flex size-full min-h-0 min-w-0 flex-col"
      onPointerDownCapture={() => onChange((old) => focusPane(old, pane.id))}
      onFocusCapture={() => onChange((old) => focusPane(old, pane.id))}
    >
      <TabStrip
        pane={pane}
        isFocused={isOnly || layout.activePane === pane.id}
        panelId={panelId}
        onActivate={(id) => onChange((old) => activateTab(old, id))}
        onClose={(id) => onChange((old) => closeTab(old, id))}
        onDropTab={(id, before) =>
          onChange((old) => moveTab(old, id, pane.id, "center", before))
        }
        onDragChange={onDragChange}
      />
      <div
        id={panelId}
        role={tab ? "tabpanel" : undefined}
        aria-labelledby={tab ? `${tab.id}-label` : undefined}
        className="relative min-h-0 flex-1"
      >
        {!tab && (
          <EmptyState
            title={t("workspace.emptyTitle")}
            description={t("workspace.emptyDescription", {
              shortcut: shortcutFor("view.palette") ?? "",
            })}
            action={<CommandButton action="go.traffic" variant="outline" />}
          />
        )}
        {tab?.area === "settings" && (
          <React.Suspense fallback={<LoadingState name={t("area.settings")} />}>
            <SettingsView
              group={settingsGroup}
              onGroupChange={onSettingsGroupChange}
            />
          </React.Suspense>
        )}
        {tab?.area === "agent" && (
          <AgentPane
            isPanel={false}
            onSettings={(group) => {
              onSettingsGroupChange(group)
              run("go.settings")
            }}
          />
        )}
        {tab && tab.area !== "settings" && tab.area !== "agent" && (
          <AreaView
            key={tab.id}
            area={tab.area}
            view={tab.view}
            onViewChange={(view: ViewId) =>
              onChange((old) => setView(old, tab.id, view))
            }
          />
        )}
        {isDragging && (
          <div
            className="absolute inset-0 z-20"
            onDragOver={(event) => {
              if (!event.dataTransfer.types.includes(TAB_DATA)) return
              event.preventDefault()
              setPlace(placeOf(event))
            }}
            onDragLeave={() => setPlace(null)}
            onDrop={(event) => {
              const id = event.dataTransfer.getData(TAB_DATA)
              if (id === "") return
              event.preventDefault()
              const target = placeOf(event)
              setPlace(null)
              onDragChange(false)
              onChange((old) => moveTab(old, id, pane.id, target))
            }}
          >
            {place && <DropPreview place={place} />}
          </div>
        )}
      </div>
    </div>
  )
}

const PREVIEW: Readonly<Record<DropPlace, string>> = {
  center: "inset-0",
  left: "inset-y-0 left-0 w-1/2",
  right: "inset-y-0 right-0 w-1/2",
  top: "inset-x-0 top-0 h-1/2",
  bottom: "inset-x-0 bottom-0 h-1/2",
}

function DropPreview({ place }: { place: DropPlace }) {
  return (
    <div
      className={cn(
        "pointer-events-none absolute flex items-center justify-center border border-link bg-background/80 text-xs text-foreground",
        PREVIEW[place]
      )}
    >
      {t("workspace.dropHere")}
    </div>
  )
}
