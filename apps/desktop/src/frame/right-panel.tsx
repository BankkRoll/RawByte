import { XIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from "@rawbyte/ui/components/tabs"

import { AgentPane } from "@/agent/agent-pane"
import type { OpenSettings } from "@/agent/open-settings"
import { t } from "@/messages"
import { EmptyState } from "@/states/screen-states"

/** The views of the side panel. */
export const PANEL_VIEWS = ["agent", "notes", "details"] as const

/** Names one view of the side panel. */
export type PanelView = (typeof PANEL_VIEWS)[number]

/** The agent, notes, or the details of what is selected. */
export function RightPanel({
  view,
  onViewChange,
  onClose,
  onOpenSettings,
}: {
  view: PanelView
  onViewChange: (view: PanelView) => void
  onClose: () => void
  onOpenSettings: OpenSettings
}) {
  return (
    <aside aria-label={t("panel.label")} className="h-full min-w-0 bg-sidebar">
      <Tabs
        value={view}
        onValueChange={(value) => {
          const next = PANEL_VIEWS.find((candidate) => candidate === value)
          if (next) onViewChange(next)
        }}
        className="h-full gap-0"
      >
        <div className="flex h-9 shrink-0 items-center justify-between border-b pr-1 pl-1">
          <TabsList variant="line" className="h-full!">
            {PANEL_VIEWS.map((id) => (
              <TabsTrigger key={id} value={id}>
                {t(`panel.${id}`)}
              </TabsTrigger>
            ))}
          </TabsList>
          <ActionButton
            label={t("panel.close")}
            variant="ghost"
            size="icon-sm"
            tooltipSide="left"
            onClick={onClose}
          >
            <XIcon />
          </ActionButton>
        </div>
        {PANEL_VIEWS.map((id) => (
          <TabsContent key={id} value={id} className="flex min-h-0">
            {id === "agent" ? (
              <AgentPane isPanel onSettings={onOpenSettings} />
            ) : (
              <EmptyState
                title={t(`panel.${id}Title`)}
                description={t(`panel.${id}Description`)}
              />
            )}
          </TabsContent>
        ))}
      </Tabs>
    </aside>
  )
}
