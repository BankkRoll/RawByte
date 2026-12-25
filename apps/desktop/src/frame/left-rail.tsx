import {
  CaretLineLeftIcon,
  CaretLineRightIcon,
  DotsThreeOutlineIcon,
} from "@phosphor-icons/react"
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
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
} from "@rawbyte/ui/components/sidebar"

import { useActions } from "@/actions/action-context"
import {
  AREA_ICONS,
  type AreaId,
  areaTitle,
  MORE_AREAS,
  RAIL_AREAS,
} from "@/areas/areas"
import { t } from "@/messages"

/** Marks the active item with a line as well as a fill, so that color is never the only sign. */
const ITEM =
  "relative data-active:before:absolute data-active:before:inset-y-0 data-active:before:left-0 data-active:before:w-0.5 data-active:before:bg-link"

/** The areas of the app, with or without their names. */
export function LeftRail({
  active,
  hasLabels,
}: {
  active: AreaId | null
  hasLabels: boolean
}) {
  const { run, reasonFor } = useActions()
  const isMoreActive = MORE_AREAS.some((area) => area === active)
  const LabelIcon = hasLabels ? CaretLineLeftIcon : CaretLineRightIcon
  const labelText = t(hasLabels ? "rail.collapse" : "rail.expand")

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
          <SidebarContent className="overflow-x-hidden! overflow-y-auto! py-2 pr-[7px] pl-2">
            <SidebarMenu className="gap-0.5">
              {RAIL_AREAS.map((area) => (
                <RailItem key={area} area={area} isActive={area === active} />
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
              {reasonFor("view.railLabels") === undefined && (
                <SidebarMenuItem>
                  <SidebarMenuButton
                    tooltip={labelText}
                    aria-label={labelText}
                    onClick={() => run("view.railLabels")}
                  >
                    <LabelIcon />
                    <span>{labelText}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              )}
            </SidebarMenu>
          </SidebarFooter>
        </Sidebar>
      </nav>
    </SidebarProvider>
  )
}

function RailItem({ area, isActive }: { area: AreaId; isActive: boolean }) {
  const { run, shortcutFor } = useActions()
  const AreaIcon = AREA_ICONS[area]
  const title = t(areaTitle(area))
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
        <span>{title}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  )
}
