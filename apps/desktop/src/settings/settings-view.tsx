import * as React from "react"
import { MagnifyingGlassIcon } from "@phosphor-icons/react"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@rawbyte/ui/components/input-group"
import { cn } from "cn"

import { useCapture } from "@/capture/capture-context"
import { ProxySettings } from "@/capture/proxy-settings"
import { t } from "@/messages"
import { r } from "@/messages/removal"
import { w } from "@/messages/welcome"
import { PermissionSettings } from "@/permissions/permission-settings"
import { RemovalSettings } from "@/removal/removal-settings"
import { NoMatchState } from "@/states/screen-states"

import { AppearanceSettings } from "./appearance-settings"
import { SETTINGS_GROUPS, type SettingsGroup } from "./groups"
import { NameSetting } from "./name-setting"
import { ShortcutSettings } from "./shortcut-settings"

/** The names of the settings that work without the engine, for the search. */
const LOCAL_SETTINGS: Readonly<Partial<Record<SettingsGroup, string>>> = {
  ai: w("ready.name"),
  privacy: r("title"),
}

/** Whether a group's name or one of its settings contains the search text. */
function matches(group: SettingsGroup, query: string): boolean {
  const text = `${t(`settings.${group}`)} ${t(`settings.${group}.items`)} ${LOCAL_SETTINGS[group] ?? ""}`
  return text.toLowerCase().includes(query.trim().toLowerCase())
}

/** The settings screen: a searchable list of groups, and one readable column. */
export default function SettingsView({
  group,
  onGroupChange,
}: {
  group: SettingsGroup
  onGroupChange: (group: SettingsGroup) => void
}) {
  const [query, setQuery] = React.useState("")
  const groups = SETTINGS_GROUPS.filter((candidate) =>
    matches(candidate, query)
  )

  return (
    <div className="@container/settings size-full">
      <div className="flex size-full min-h-0 flex-col @min-[640px]/settings:flex-row">
        <h1 className="sr-only">{t("area.settings")}</h1>
        <div className="flex shrink-0 flex-col border-b @min-[640px]/settings:w-56 @min-[640px]/settings:border-r @min-[640px]/settings:border-b-0">
          <div className="border-b p-2">
            <InputGroup className="h-(--control-height)">
              <InputGroupAddon>
                <MagnifyingGlassIcon />
              </InputGroupAddon>
              <InputGroupInput
                type="search"
                aria-label={t("settings.search")}
                placeholder={t("settings.search")}
                value={query}
                spellCheck={false}
                onChange={(event) => setQuery(event.target.value)}
              />
            </InputGroup>
          </div>
          <nav
            aria-label={t("settings.groups")}
            className="flex min-h-0 gap-0.5 overflow-auto p-2 @max-[640px]/settings:no-scrollbar @min-[640px]/settings:flex-1 @min-[640px]/settings:flex-col"
            onWheel={(event) => {
              // The row has no visible scrollbar, and most mice have no sideways wheel.
              event.currentTarget.scrollLeft += event.deltaY
            }}
          >
            {groups.map((id) => (
              <button
                key={id}
                type="button"
                aria-current={id === group ? "page" : undefined}
                className={cn(
                  "relative flex h-(--control-height) shrink-0 items-center px-3 text-left text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  id === group
                    ? "bg-accent font-medium text-accent-foreground before:absolute before:inset-y-0 before:left-0 before:w-0.5 before:bg-link"
                    : "text-muted-foreground hover:bg-accent hover:text-accent-foreground"
                )}
                onClick={() => onGroupChange(id)}
              >
                {t(`settings.${id}`)}
              </button>
            ))}
          </nav>
        </div>
        <div
          className="min-h-0 min-w-0 flex-1 overflow-y-auto"
          // Keeps the column in place when a longer group shows a scrollbar.
          style={{ scrollbarGutter: "stable" }}
        >
          {groups.length === 0 ? (
            <NoMatchState filters={query} onClear={() => setQuery("")} />
          ) : (
            <div className="mx-auto max-w-2xl px-4 py-6">
              <h2 className="border-b pb-4 text-base font-medium">
                {t(`settings.${group}`)}
              </h2>
              <GroupContent group={group} />
            </div>
          )}
        </div>
      </div>
    </div>
  )
}

function GroupContent({ group }: { group: SettingsGroup }) {
  const capture = useCapture()
  if (group === "appearance") return <AppearanceSettings />
  if (group === "shortcuts") return <ShortcutSettings />
  if (group === "permissions") return <PermissionSettings />
  if (group === "proxy" && capture) return <ProxySettings store={capture} />
  return (
    <>
      {group === "ai" && <NameSetting />}
      {group === "privacy" && <RemovalSettings />}
      <EngineSettings group={group} />
    </>
  )
}

/** What the engine stores for a group. */
function EngineSettings({
  group,
}: {
  group: Exclude<SettingsGroup, "appearance" | "shortcuts" | "permissions">
}) {
  return (
    <div className="flex flex-col gap-2 py-4 text-xs/5">
      <h3 className="text-sm font-medium">{t("settings.needsEngineTitle")}</h3>
      <p className="text-muted-foreground">{t("settings.needsEngine")}</p>
      <ul className="border">
        {t(`settings.${group}.items`)
          .split(", ")
          .map((item) => (
            <li
              key={item}
              className="border-b px-3 py-1.5 first-letter:uppercase last:border-b-0"
            >
              {item}
            </li>
          ))}
      </ul>
    </div>
  )
}
