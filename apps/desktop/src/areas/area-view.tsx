import * as React from "react"
import { MagnifyingGlassIcon } from "@phosphor-icons/react"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@rawbyte/ui/components/input-group"
import { Kbd } from "@rawbyte/ui/components/kbd"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"

import { useActions } from "@/actions/action-context"
import { useCapture } from "@/capture/capture-context"
import { useDecoder } from "@/decoder/decoder-context"
import { t } from "@/messages"
import { useReplay } from "@/replay/replay-context"
import { useProjects } from "@/projects/projects-context"
import { LoadingState } from "@/states/screen-states"
import { useTraffic } from "@/traffic/traffic-context"

import { areaTitle } from "./areas"
import { LAYOUTS, type PaneArea, type ViewId } from "./layouts"
import { PaneTree } from "./pane-tree"
import {
  DecoderScreen,
  InterceptScreen,
  NoProject,
  ProjectHome,
  ReplayScreen,
  TrafficScreen,
  usePreloadedScreens,
} from "./screens"
import { Toolbar } from "./toolbar"

/**
 * One area: its views, its toolbar and its panes.
 *
 * @param props.view The open view, or null for the first one.
 */
export function AreaView({
  area,
  view,
  onViewChange,
}: {
  area: PaneArea
  view: ViewId | null
  onViewChange: (view: ViewId) => void
}) {
  const views = LAYOUTS[area]
  const current = views.find(({ id }) => id === view) ?? views[0]
  const name = t(areaTitle(area))
  const panelId = React.useId()
  const traffic = useTraffic()
  const capture = useCapture()
  const decoder = useDecoder()
  const projects = useProjects()
  // While the lists are read for the first time, nobody knows whether a project is open.
  const hasNoProject =
    projects !== null &&
    projects.state.lists !== null &&
    projects.state.open === null &&
    (current.id === "history" ||
      current.id === "intercept" ||
      current.id === "replay")
  const replay = useReplay()
  usePreloadedScreens()
  const hasTraffic = traffic !== null && current.id === "history"

  return (
    <div className="flex size-full min-h-0 flex-col">
      <h1 className="sr-only">{name}</h1>
      <div className="flex h-[calc(var(--control-height)+0.75rem)] shrink-0 items-center gap-2 border-b px-(--pane-padding)">
        {views.length > 1 && (
          <Tabs
            value={current.id}
            onValueChange={(value) => {
              const next = views.find(({ id }) => id === value)
              if (next) onViewChange(next.id)
            }}
            className="shrink-0"
          >
            <TabsList
              aria-label={t("workspace.views", { name })}
              className="h-(--control-height)!"
            >
              {views.map(({ id }) => (
                <TabsTrigger key={id} value={id} aria-controls={panelId}>
                  {t(`view.${id}`)}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
        )}
        <Toolbar key={current.id} actions={current.actions} name={name} />
      </div>
      {current.hasQueryBar && !hasTraffic && !hasNoProject && <QueryBar />}
      <div
        id={panelId}
        role={views.length > 1 ? "tabpanel" : undefined}
        aria-label={views.length > 1 ? t(`view.${current.id}`) : undefined}
        className="min-h-0 flex-1"
      >
        <React.Suspense fallback={<LoadingState name={name} />}>
          {hasTraffic ? (
            <TrafficScreen traffic={traffic} />
          ) : traffic !== null && replay !== null && current.id === "replay" ? (
            <ReplayScreen
              store={replay}
              traffic={traffic}
              layout={current.layout}
              name={t("view.replay")}
            />
          ) : capture !== null && current.id === "intercept" ? (
            <InterceptScreen
              store={capture}
              layout={current.layout}
              name={t("view.intercept")}
            />
          ) : decoder !== null && current.id === "decoder" ? (
            <DecoderScreen
              store={decoder}
              layout={current.layout}
              name={t("view.decoder")}
            />
          ) : projects !== null && current.id === "project" ? (
            <ProjectHome layout={current.layout} name={t("view.project")} />
          ) : hasNoProject ? (
            <NoProject />
          ) : (
            <PaneTree
              key={current.id}
              spec={current.layout}
              name={t(`view.${current.id}`)}
            />
          )}
        </React.Suspense>
      </div>
    </div>
  )
}

function QueryBar() {
  const { reasonFor, shortcutFor } = useActions()
  const reasonId = React.useId()
  const reason = reasonFor("traffic.query")
  const shortcut = shortcutFor("traffic.query")
  return (
    <div className="flex h-[calc(var(--control-height)+0.75rem)] shrink-0 items-center border-b px-(--pane-padding)">
      <InputGroup className="h-(--control-height)">
        <InputGroupAddon>
          <MagnifyingGlassIcon />
        </InputGroupAddon>
        <InputGroupInput
          aria-label={t("query.label")}
          aria-describedby={reason && reasonId}
          aria-disabled={reason !== undefined || undefined}
          readOnly={reason !== undefined}
          placeholder={t("query.placeholder")}
          title={reason}
          spellCheck={false}
          autoComplete="off"
        />
        {shortcut && (
          <InputGroupAddon align="inline-end">
            <Kbd>{shortcut}</Kbd>
          </InputGroupAddon>
        )}
      </InputGroup>
      {reason && (
        <span id={reasonId} hidden>
          {reason}
        </span>
      )}
    </div>
  )
}
