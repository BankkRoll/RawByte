import * as React from "react"
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@rawbyte/ui/components/resizable"
import { Toaster } from "@rawbyte/ui/components/sonner"
import { TooltipProvider } from "@rawbyte/ui/components/tooltip"
import { toast } from "sonner"

import { ActionContext } from "@/actions/action-context"
import {
  type ActionId,
  actionTitle,
  isLocal,
  type LocalActionId,
} from "@/actions/actions"
import { unavailableReason } from "@/actions/availability"
import { defaultBindings } from "@/actions/bindings"
import { displayChord } from "@/actions/chords"
import { CommandPalette } from "@/actions/command-palette"
import { useShortcuts } from "@/actions/use-shortcuts"
import type { AreaId } from "@/areas/areas"
import { ENGINE_STATUS } from "@/engine/status"
import { BottomBar } from "@/frame/bottom-bar"
import { LeftRail } from "@/frame/left-rail"
import { type PanelView, RightPanel } from "@/frame/right-panel"
import { TopBar } from "@/frame/top-bar"
import { useWindowSize } from "@/frame/window-size"
import { t } from "@/messages"
import { PLATFORM } from "@/platform/platform"
import { useAppearance } from "@/settings/appearance-context"
import type { SettingsGroup } from "@/settings/groups"
import {
  activePaneOf,
  activeTabOf,
  closeTab,
  createLayout,
  cycleTab,
  focusNextPane,
  type Layout,
  moveTabToNextPane,
  newTab,
  openArea,
  panesOf,
  splitPane,
} from "@/workspace/layout"
import { Workspace } from "@/workspace/workspace"

const PANEL_WIDTH = { wide: 360, narrow: 320, min: 280, max: 640 } as const

/** The whole window: top bar, left rail, workspace, side panel and bottom bar. */
export function App() {
  const windowSize = useWindowSize()
  const { appearance, change: changeAppearance } = useAppearance()
  const [layout, setLayout] = React.useState<Layout>(() =>
    createLayout("traffic")
  )
  const [bindings, setBindings] = React.useState(() =>
    defaultBindings(PLATFORM)
  )
  const [isPaletteOpen, setIsPaletteOpen] = React.useState(false)
  const [isRailShown, setIsRailShown] = React.useState(true)
  const [isRailOverlayOpen, setIsRailOverlayOpen] = React.useState(false)
  const [hasRailLabels, setHasRailLabels] = React.useState(true)
  const [isPanelOpen, setIsPanelOpen] = React.useState(false)
  const [panelView, setPanelView] = React.useState<PanelView>("agent")
  const [settingsGroup, setSettingsGroup] =
    React.useState<SettingsGroup>("appearance")

  const isZoomed = windowSize === "zoomed"
  const hasRoomForRailLabels = !isZoomed && windowSize !== "compact"
  const isPanelBeside = windowSize === "standard" || windowSize === "wide"
  const isRailVisible = isZoomed ? isRailOverlayOpen : isRailShown

  const activePane = activePaneOf(layout)
  const activeTab = activeTabOf(activePane)

  const go = (area: AreaId) => () => {
    setLayout((old) => openArea(old, area))
    setIsRailOverlayOpen(false)
  }

  const handlers: Readonly<Record<LocalActionId, () => void>> = {
    "go.traffic": go("traffic"),
    "go.replay": go("replay"),
    "go.map": go("map"),
    "go.identities": go("identities"),
    "go.fuzz": go("fuzz"),
    "go.scanner": go("scanner"),
    "go.flows": go("flows"),
    "go.rules": go("rules"),
    "go.findings": go("findings"),
    "go.coverage": go("coverage"),
    "go.packs": go("packs"),
    "go.callbacks": go("callbacks"),
    "go.browser": go("browser"),
    "go.decoder": go("decoder"),
    "go.project": go("project"),
    "go.scope": go("scope"),
    "go.settings": go("settings"),
    "view.palette": () => setIsPaletteOpen((isOpen) => !isOpen),
    "view.rail": () =>
      isZoomed
        ? setIsRailOverlayOpen((isOpen) => !isOpen)
        : setIsRailShown((isShown) => !isShown),
    "view.railLabels": () => setHasRailLabels((hasLabels) => !hasLabels),
    "view.agent": () => setIsPanelOpen((isOpen) => !isOpen),
    "view.themeDark": () => changeAppearance({ theme: "dark" }),
    "view.themeLight": () => changeAppearance({ theme: "light" }),
    "view.themeSystem": () => changeAppearance({ theme: "system" }),
    "view.density": () =>
      changeAppearance({
        density: appearance.density === "compact" ? "comfortable" : "compact",
      }),
    "tabs.new": () => setLayout(newTab),
    "tabs.close": () =>
      setLayout((old) => closeTab(old, activePaneOf(old).activeTab ?? "")),
    "tabs.next": () => setLayout((old) => cycleTab(old, 1)),
    "tabs.previous": () => setLayout((old) => cycleTab(old, -1)),
    "tabs.splitRight": () => setLayout((old) => splitPane(old, "row")),
    "tabs.splitDown": () => setLayout((old) => splitPane(old, "column")),
    "tabs.nextPane": () => setLayout(focusNextPane),
    "tabs.moveToNextPane": () => setLayout(moveTabToNextPane),
  }

  const reasonFor = (id: ActionId) =>
    unavailableReason(id, {
      engine: ENGINE_STATUS,
      tabs: activePane.tabs.length,
      panes: panesOf(layout.root).length,
      hasRoomForRailLabels,
    }) ?? undefined

  const run = (id: ActionId) => {
    const reason = reasonFor(id)
    if (reason === undefined && isLocal(id)) handlers[id]()
    else if (reason !== undefined) {
      toast.warning(t(actionTitle(id)), { id, description: reason })
    }
  }

  const shortcutFor = (id: ActionId) => {
    const chord = bindings.get(id)
    return chord ? displayChord(chord, PLATFORM) : undefined
  }

  useShortcuts(bindings, activeTab?.view === "intercept", run)

  const panel = (
    <RightPanel
      view={panelView}
      onViewChange={setPanelView}
      onClose={() => setIsPanelOpen(false)}
    />
  )
  const workspace = (
    <Workspace
      layout={layout}
      onChange={setLayout}
      settingsGroup={settingsGroup}
      onSettingsGroupChange={setSettingsGroup}
    />
  )
  const panelWidth =
    windowSize === "wide" ? PANEL_WIDTH.wide : PANEL_WIDTH.narrow

  return (
    <ActionContext
      value={{ bindings, setBindings, run, reasonFor, shortcutFor }}
    >
      <TooltipProvider delayDuration={400}>
        <div className="flex h-dvh flex-col overflow-hidden">
          <a
            href="#workspace"
            className="sr-only z-50 bg-background text-xs focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:border focus:p-2"
          >
            {t("app.skipToWorkspace")}
          </a>
          <TopBar
            isNarrow={isZoomed}
            onOpenSettings={(group) => {
              setSettingsGroup(group)
              run("go.settings")
            }}
            onOpenApprovals={() => {
              setPanelView("agent")
              setIsPanelOpen(true)
            }}
          />
          <div className="relative flex min-h-0 flex-1">
            {isRailVisible && isZoomed && (
              <button
                type="button"
                aria-label={t("rail.close")}
                className="absolute inset-0 z-30 bg-overlay"
                onClick={() => setIsRailOverlayOpen(false)}
              />
            )}
            {isRailVisible && (
              <div
                className={
                  isZoomed ? "absolute inset-y-0 left-0 z-30" : "shrink-0"
                }
              >
                <LeftRail
                  active={activeTab?.area ?? null}
                  hasLabels={
                    isZoomed || (hasRailLabels && hasRoomForRailLabels)
                  }
                />
              </div>
            )}
            <div className="relative min-w-0 flex-1">
              {isPanelOpen && isPanelBeside ? (
                <ResizablePanelGroup
                  key={panelWidth}
                  orientation="horizontal"
                  resizeTargetMinimumSize={{ fine: 9, coarse: 24 }}
                >
                  <ResizablePanel id="workspace-panel" minSize={480}>
                    {workspace}
                  </ResizablePanel>
                  <ResizableHandle aria-label={t("panel.divider")} />
                  <ResizablePanel
                    id="side-panel"
                    defaultSize={panelWidth}
                    minSize={PANEL_WIDTH.min}
                    maxSize={PANEL_WIDTH.max}
                    groupResizeBehavior="preserve-pixel-size"
                  >
                    {panel}
                  </ResizablePanel>
                </ResizablePanelGroup>
              ) : (
                workspace
              )}
              {isPanelOpen && !isPanelBeside && (
                <div
                  className="absolute inset-y-0 right-0 z-20 w-90 max-w-full border-l"
                  data-testid="panel-overlay"
                >
                  {panel}
                </div>
              )}
            </div>
          </div>
          <BottomBar isNarrow={isZoomed} />
        </div>
        <CommandPalette
          isOpen={isPaletteOpen}
          onOpenChange={setIsPaletteOpen}
        />
        <Toaster position="bottom-right" offset={{ bottom: 34, right: 8 }} />
      </TooltipProvider>
    </ActionContext>
  )
}
