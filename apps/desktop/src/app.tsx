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
import { ScreenActions } from "@/actions/screen-actions"
import { useShortcuts } from "@/actions/use-shortcuts"
import { AgentProvider } from "@/agent/agent-context"
import type { ChatSource } from "@/agent/source"
import type { AreaId } from "@/areas/areas"
import { CaptureBar } from "@/capture/capture-bar"
import { CaptureProvider } from "@/capture/capture-context"
import type { CaptureSource } from "@/capture/source"
import { DecoderProvider } from "@/decoder/decoder-context"
import type { DecoderSource } from "@/decoder/source"
import { LeavingQuestion } from "@/engine/leaving-question"
import { useEngineStatus } from "@/engine/status"
import { BottomBar } from "@/frame/bottom-bar"
import { LeftRail } from "@/frame/left-rail"
import { type PanelView, RightPanel } from "@/frame/right-panel"
import { TopBar } from "@/frame/top-bar"
import { useWindowSize } from "@/frame/window-size"
import { t } from "@/messages"
import { PLATFORM } from "@/platform/platform"
import { useProjects } from "@/projects/projects-context"
import type { ProjectQuestions } from "@/projects/questions"
import { ReplayProvider } from "@/replay/replay-context"
import type { ReplaySource } from "@/replay/source"
import { useAppearance } from "@/settings/appearance-context"
import type { SettingsGroup } from "@/settings/groups"
import type { TrafficSource } from "@/traffic/source"
import { TrafficProvider } from "@/traffic/traffic-context"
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

/** Loaded right after the first screen, because nobody can use it before. */
const ProjectActions = React.lazy(async () => ({
  default: (await import("@/projects/project-actions")).ProjectActions,
}))

/**
 * The whole window: top bar, left rail, workspace, side panel and bottom bar.
 *
 * @param props.traffic The traffic of the open project, or null without an engine.
 * @param props.capture The proxy of the open project, or null without an engine.
 * @param props.replay Sends requests, or null without an engine.
 * @param props.questions What waits for the person in the open project, or null without an engine.
 * @param props.chat The conversations of the open project, or null without a model.
 * @param props.decoder Runs transforms, or null without an engine.
 * @param props.startIn The settings to open first, instead of Traffic.
 */
export function App({
  traffic = null,
  capture = null,
  replay = null,
  questions = null,
  chat = null,
  decoder = null,
  startIn,
}: {
  traffic?: TrafficSource | null
  capture?: CaptureSource | null
  replay?: ReplaySource | null
  questions?: ProjectQuestions | null
  chat?: ChatSource | null
  decoder?: DecoderSource | null
  startIn?: SettingsGroup | undefined
}) {
  const windowSize = useWindowSize()
  const engineStatus = useEngineStatus()
  const projectId = useProjects()?.state.open?.id
  const { appearance, change: changeAppearance } = useAppearance()
  const [layout, setLayout] = React.useState<Layout>(() =>
    createLayout(startIn ? "settings" : "traffic")
  )
  const [bindings, setBindings] = React.useState(() =>
    defaultBindings(PLATFORM)
  )
  const [screenActions] = React.useState(() => new ScreenActions())
  const [isPaletteOpen, setIsPaletteOpen] = React.useState(false)
  const [isRailShown, setIsRailShown] = React.useState(true)
  const [isRailOverlayOpen, setIsRailOverlayOpen] = React.useState(false)
  const [hasRailLabels, setHasRailLabels] = React.useState(true)
  const [isPanelOpen, setIsPanelOpen] = React.useState(false)
  const [panelView, setPanelView] = React.useState<PanelView>("agent")
  const [settingsGroup, setSettingsGroup] = React.useState<SettingsGroup>(
    startIn ?? "appearance"
  )

  const isZoomed = windowSize === "zoomed"
  const hasRoomForRailLabels = !isZoomed && windowSize !== "compact"
  const isPanelBeside = windowSize === "standard" || windowSize === "wide"
  const isRailDocked = !isZoomed && isRailShown
  const isRailOver = !hasRoomForRailLabels && isRailOverlayOpen
  const hasDockedLabels = isRailDocked && hasRailLabels && hasRoomForRailLabels

  React.useEffect(() => {
    if (!isRailOver) return
    const close = (event: KeyboardEvent) => {
      // An open menu inside the sidebar takes the key first.
      if (event.key === "Escape" && !event.defaultPrevented) {
        setIsRailOverlayOpen(false)
      }
    }
    window.addEventListener("keydown", close)
    return () => window.removeEventListener("keydown", close)
  }, [isRailOver])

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
    "go.agent": go("agent"),
    "view.palette": () => setIsPaletteOpen((isOpen) => !isOpen),
    "view.rail": () => {
      if (!hasRoomForRailLabels) setIsRailOverlayOpen((isOpen) => !isOpen)
      else if (isRailShown) setHasRailLabels((hasLabels) => !hasLabels)
      else setIsRailShown(true)
    },
    "view.railHidden": () => {
      setIsRailShown((isShown) => !isShown)
      setIsRailOverlayOpen(false)
    },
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

  const reasonFor = (id: ActionId) => {
    const offered = screenActions.find(id)
    if (offered) return offered.reason
    const reason = unavailableReason(id, {
      engine: engineStatus,
      tabs: activePane.tabs.length,
      panes: panesOf(layout.root).length,
      hasRoomForRail: !isZoomed,
    })
    if (reason !== null) return reason
    return isLocal(id) ? undefined : t("unavailable.noScreen")
  }

  const run = (id: ActionId) => {
    const reason = reasonFor(id)
    if (reason !== undefined) {
      toast.warning(t(actionTitle(id)), { id, description: reason })
    } else if (isLocal(id)) handlers[id]()
    else screenActions.find(id)?.run()
  }

  const shortcutFor = (id: ActionId) => {
    const chord = bindings.get(id)
    return chord ? displayChord(chord, PLATFORM) : undefined
  }

  useShortcuts(bindings, activeTab?.view === "intercept", run)

  const openSettings = (group: SettingsGroup) => {
    setSettingsGroup(group)
    run("go.settings")
  }
  const showAgentPanel = () => {
    setPanelView("agent")
    setIsPanelOpen(true)
  }

  const panel = (
    <RightPanel
      view={panelView}
      onViewChange={setPanelView}
      onClose={() => setIsPanelOpen(false)}
      onOpenSettings={openSettings}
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
      value={{
        bindings,
        setBindings,
        screenActions,
        run,
        reasonFor,
        shortcutFor,
      }}
    >
      <TooltipProvider delayDuration={400}>
        <CaptureProvider source={capture}>
          <DecoderProvider source={decoder}>
            <TrafficProvider key={projectId ?? "none"} source={traffic}>
              <ReplayProvider source={replay}>
                <AgentProvider
                  source={chat}
                  onShow={() => {
                    if (activeTab?.area !== "agent") showAgentPanel()
                  }}
                >
                  <div className="flex h-dvh flex-col overflow-hidden">
                    <a
                      href="#workspace"
                      className="sr-only z-50 bg-background text-xs focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:border focus:p-2"
                    >
                      {t("app.skipToWorkspace")}
                    </a>
                    <TopBar
                      isNarrow={isZoomed}
                      sidebar={
                        hasDockedLabels
                          ? "names"
                          : isRailDocked
                            ? "icons"
                            : "hidden"
                      }
                      isSidebarOpen={hasDockedLabels || isRailOver}
                      onOpenSettings={openSettings}
                      onOpenApprovals={showAgentPanel}
                    />
                    <LeavingQuestion />
                    <CaptureBar />
                    <React.Suspense>
                      <ProjectActions questions={questions} />
                    </React.Suspense>
                    <div className="relative flex min-h-0 flex-1">
                      {isRailOver && (
                        <button
                          type="button"
                          aria-label={t("rail.close")}
                          className="absolute inset-0 z-30 bg-overlay"
                          onClick={() => setIsRailOverlayOpen(false)}
                        />
                      )}
                      {(isRailDocked || isRailOver) && (
                        <div className={isRailDocked ? "shrink-0" : undefined}>
                          {/* The width below an open sidebar stays, so that nothing moves. */}
                          {isRailDocked && isRailOver && (
                            <div className="h-full w-12" />
                          )}
                          <div
                            className={
                              isRailOver
                                ? "absolute inset-y-0 left-0 z-30"
                                : "h-full"
                            }
                          >
                            <LeftRail
                              active={activeTab?.area ?? null}
                              hasLabels={isRailOver || hasDockedLabels}
                            />
                          </div>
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
                  <Toaster
                    position="bottom-right"
                    offset={{ bottom: 34, right: 8 }}
                  />
                </AgentProvider>
              </ReplayProvider>
            </TrafficProvider>
          </DecoderProvider>
        </CaptureProvider>
      </TooltipProvider>
    </ActionContext>
  )
}
