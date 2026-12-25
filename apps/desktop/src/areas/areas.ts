import {
  ArrowsClockwiseIcon,
  BinocularsIcon,
  BroadcastIcon,
  BugIcon,
  CrosshairIcon,
  FlowArrowIcon,
  FolderOpenIcon,
  GearSixIcon,
  GlobeSimpleIcon,
  GraphIcon,
  type Icon,
  ListChecksIcon,
  PackageIcon,
  PulseIcon,
  RobotIcon,
  ShuffleIcon,
  TargetIcon,
  TextAaIcon,
  UserSwitchIcon,
} from "@phosphor-icons/react"

import type { MessageKey } from "@/messages"

/** The areas on the left rail, in order. `Mod+1` to `Mod+9` open the first nine. */
export const RAIL_AREAS = [
  "traffic",
  "replay",
  "map",
  "identities",
  "fuzz",
  "scanner",
  "flows",
  "rules",
  "findings",
  "coverage",
  "packs",
] as const

/** The areas in the More group at the end of the rail. */
export const MORE_AREAS = ["callbacks", "browser", "decoder"] as const

/** The areas opened from the top bar, the bottom of the rail or the side panel. */
export const OTHER_AREAS = ["project", "scope", "settings", "agent"] as const

/** Every area of the app. */
export const AREAS = [...RAIL_AREAS, ...MORE_AREAS, ...OTHER_AREAS] as const

/** Names one area. */
export type AreaId = (typeof AREAS)[number]

/** The icon of each area. */
export const AREA_ICONS: Readonly<Record<AreaId, Icon>> = {
  traffic: PulseIcon,
  replay: ArrowsClockwiseIcon,
  map: GraphIcon,
  identities: UserSwitchIcon,
  fuzz: ShuffleIcon,
  scanner: BinocularsIcon,
  flows: FlowArrowIcon,
  rules: CrosshairIcon,
  findings: BugIcon,
  coverage: ListChecksIcon,
  packs: PackageIcon,
  callbacks: BroadcastIcon,
  browser: GlobeSimpleIcon,
  decoder: TextAaIcon,
  project: FolderOpenIcon,
  scope: TargetIcon,
  settings: GearSixIcon,
  agent: RobotIcon,
}

/** Returns the message that names an area. */
export function areaTitle(area: AreaId): MessageKey {
  return `area.${area}`
}
