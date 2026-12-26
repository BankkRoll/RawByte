import { DotsThreeOutlineIcon } from "@phosphor-icons/react"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Kbd } from "@rawbyte/ui/components/kbd"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
} from "@rawbyte/ui/components/sidebar"
import { cn } from "cn"

import { useActions } from "@/actions/action-context"
import {
  AREA_ICONS,
  type AreaId,
  areaTitle,
  MORE_AREAS,
  RAIL_AREAS,
} from "@/areas/areas"
import { useCapture, useCaptureView } from "@/capture/capture-context"
import { t } from "@/messages"
import { f } from "@/messages/capture-frame"
import { formatCount } from "@/traffic/formats"

import { SidebarProjectMenu } from "./project-menu"

/** Marks the active item with a line as well as a fill, so that color is never the only sign. */
const ITEM =
  "relative data-active:before:absolute data-active:before:inset-y-0 data-active:before:left-0 data-active:before:w-0.5 data-active:before:bg-link"

/** The project and the areas of the app, with or without their names. */
export function LeftRail({
  active,
  hasLabels,
}: {
  active: AreaId | null
  hasLabels: boolean
}) {
  const { run } = useActions()
  const waiting = useCaptureView(useCapture())?.waiting ?? 0
  const isMoreActive = MORE_AREAS.some((area) => area === active)

  return (
    <SidebarProvider
      open={hasLabels}
      className="h-full min-h-0 w-auto shrink-0"
      style={{ "--sidebar-width": hasLabels ? "12.5rem" : "3rem" }}
    >
      <nav
        aria-label={t("rail.label")}
        data-collapsible={hasLabels ? "" : "icon"}
        className="group h-full border-r"
      >
        <Sidebar
          collapsible="none"
          className="w-[calc(var(--sidebar-width)-1px)]"
        >
          {/* As high as the tab strip beside it, so that both lines meet. */}
          <SidebarHeader className="h-9 shrink-0 border-b p-0">
            <SidebarProjectMenu hasLabels={hasLabels} />
          </SidebarHeader>
          <SidebarContent className="overflow-x-hidden! overflow-y-auto! py-2 pr-[7px] pl-2">
            <SidebarMenu className="gap-0.5">
              {RAIL_AREAS.map((area) => (
                <RailItem
                  key={area}
                  area={area}
                  isActive={area === active}
                  waiting={area === "traffic" ? waiting : 0}
                  hasLabel={hasLabels}
                />
              ))}
              <SidebarMenuItem>
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <SidebarMenuButton
                      isActive={isMoreActive}
                      className={ITEM}
                      tooltip={t("rail.more")}
                      aria-label={t("rail.more")}
                    >
                      <DotsThreeOutlineIcon />
                      <span>{t("rail.more")}</span>
                    </SidebarMenuButton>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    side="right"
                    align="start"
                    className="w-40"
                  >
                    {MORE_AREAS.map((area) => {
                      const AreaIcon = AREA_ICONS[area]
                      return (
                        <DropdownMenuItem
                          key={area}
                          onSelect={() => run(`go.${area}`)}
                        >
                          <AreaIcon />
                          {t(areaTitle(area))}
                        </DropdownMenuItem>
                      )
                    })}
                  </DropdownMenuContent>
                </DropdownMenu>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarContent>
          <SidebarFooter className="border-t py-2 pr-[7px] pl-2">
            <SidebarMenu className="gap-0.5">
              <RailItem area="settings" isActive={active === "settings"} />
            </SidebarMenu>
          </SidebarFooter>
        </Sidebar>
      </nav>
    </SidebarProvider>
  )
}

function RailItem({
  area,
  isActive,
  waiting = 0,
  hasLabel = true,
}: {
  area: AreaId
  isActive: boolean
  /** How many things in it wait for the person. */
  waiting?: number
  hasLabel?: boolean
}) {
  const { run, shortcutFor } = useActions()
  const AreaIcon = AREA_ICONS[area]
  const name = t(areaTitle(area))
  const count = waiting > 99 ? "99+" : String(waiting)
  const title =
    waiting === 0
      ? name
      : f("rail.waiting", { name, count: formatCount(waiting) })
  const shortcut = shortcutFor(`go.${area}`)
  return (
    <SidebarMenuItem>
      <SidebarMenuButton
        isActive={isActive}
        className={ITEM}
        aria-label={title}
        aria-current={isActive ? "page" : undefined}
        tooltip={{
          sideOffset: 4,
          children: (
            <>
              {title}
              {shortcut && <Kbd>{shortcut}</Kbd>}
            </>
          ),
        }}
        onClick={() => run(`go.${area}`)}
      >
        <AreaIcon weight={isActive ? "fill" : "regular"} />
        <span>{name}</span>
      </SidebarMenuButton>
      {waiting > 0 && (
        <span
          aria-hidden="true"
          data-testid="rail-waiting"
          className={cn(
            "pointer-events-none absolute text-warning tabular-nums",
            hasLabel
              ? "inset-y-0 right-2 flex items-center text-xs"
              : "top-0 right-0 bg-sidebar px-0.5 text-2xs/3"
          )}
        >
          {count}
        </span>
      )}
    </SidebarMenuItem>
  )
}
