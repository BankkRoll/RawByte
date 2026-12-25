import type { SettingsGroup } from "@/settings/groups"

/** Opens a group of the settings that belongs to the agent. */
export type OpenSettings = (
  group: Extract<SettingsGroup, "ai" | "permissions">
) => void
