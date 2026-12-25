import type { EngineStatus } from "@/engine/status"
import { t } from "@/messages"
import { MAX_PANES } from "@/workspace/layout"

import { type ActionId, isLocal } from "./actions"

/** What an action needs to know to decide whether it can run. */
export type Situation = {
  engine: EngineStatus
  /** Tabs in the active pane. */
  tabs: number
  panes: number
  /** Whether the window is wide enough for labels on the rail. */
  hasRoomForRailLabels: boolean
}

/**
 * Explains why an action cannot run.
 *
 * @returns The reason, ready to display, or null when the action can run.
 */
export function unavailableReason(
  id: ActionId,
  situation: Situation
): string | null {
  if (!isLocal(id)) {
    return situation.engine === "connected" ? null : t("unavailable.engine")
  }
  switch (id) {
    case "tabs.close":
      return situation.tabs === 0 ? t("unavailable.noTabs") : null
    case "tabs.next":
    case "tabs.previous":
      return situation.tabs < 2 ? t("unavailable.oneTab") : null
    case "tabs.splitRight":
    case "tabs.splitDown":
      if (situation.tabs === 0) return t("unavailable.noTabs")
      return situation.panes >= MAX_PANES
        ? t("unavailable.paneLimit", { count: MAX_PANES })
        : null
    case "tabs.nextPane":
    case "tabs.moveToNextPane":
      return situation.panes < 2 ? t("unavailable.onePane") : null
    case "view.railLabels":
      return situation.hasRoomForRailLabels ? null : t("unavailable.railLabels")
    default:
      return null
  }
}
