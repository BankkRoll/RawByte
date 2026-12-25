/** The groups on the settings screen, in order. */
export const SETTINGS_GROUPS = [
  "general",
  "appearance",
  "editor",
  "shortcuts",
  "proxy",
  "scope",
  "browser",
  "ai",
  "permissions",
  "mcp",
  "packs",
  "callbacks",
  "privacy",
  "storage",
  "remote",
  "advanced",
] as const

/** Names one group of settings. */
export type SettingsGroup = (typeof SETTINGS_GROUPS)[number]
