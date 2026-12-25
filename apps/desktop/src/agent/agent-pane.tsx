import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"

import { t } from "@/messages"
import { EmptyState, LoadingState } from "@/states/screen-states"

import { useAgent } from "./agent-context"
import type { OpenSettings } from "./open-settings"

const AgentView = React.lazy(() => import("./agent-view"))

/**
 * The agent, or how to get one. The chat itself is loaded only when there is something to show.
 *
 * @param props.isPanel Whether it is in the side panel instead of the center.
 * @param props.onSettings Opens a group of the settings.
 */
export function AgentPane({
  isPanel,
  onSettings,
}: {
  isPanel: boolean
  onSettings: OpenSettings
}) {
  const agent = useAgent()
  if (!agent) {
    return (
      <EmptyState
        title={t("panel.agentTitle")}
        description={t("panel.agentDescription")}
        action={
          <Button onClick={() => onSettings("ai")}>
            {t("panel.agentConnect")}
          </Button>
        }
      />
    )
  }
  return (
    <React.Suspense fallback={<LoadingState name={t("panel.agent")} />}>
      <AgentView agent={agent} isPanel={isPanel} onSettings={onSettings} />
    </React.Suspense>
  )
}
