import {
  CaretDownIcon,
  CaretUpDownIcon,
  FolderSimpleIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { SidebarMenuButton } from "@rawbyte/ui/components/sidebar"

import { useActions } from "@/actions/action-context"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { t } from "@/messages"

/** The open project as the first row of the sidebar. */
export function SidebarProjectMenu({ hasLabels }: { hasLabels: boolean }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <SidebarMenuButton
          tooltip={t("topBar.noProject")}
          aria-label={t("rail.project", { name: t("topBar.noProject") })}
          className="h-full px-4 font-medium group-data-[collapsible=icon]:size-full! group-data-[collapsible=icon]:px-4! focus-visible:ring-inset"
        >
          <FolderSimpleIcon />
          {hasLabels && (
            <>
              <span className="min-w-0 flex-1 truncate">
                {t("topBar.noProject")}
              </span>
              <CaretUpDownIcon className="size-3.5! text-muted-foreground" />
            </>
          )}
        </SidebarMenuButton>
      </DropdownMenuTrigger>
      <Items side={hasLabels ? "bottom" : "right"} />
    </DropdownMenu>
  )
}

/** The open project in the top bar, for a window whose sidebar is hidden. */
export function TopBarProjectMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" className="min-w-0 shrink">
          <span className="truncate">{t("topBar.noProject")}</span>
          <CaretDownIcon className="size-3" />
        </Button>
      </DropdownMenuTrigger>
      <Items side="bottom" />
    </DropdownMenu>
  )
}

function Items({ side }: { side: "bottom" | "right" }) {
  const { run } = useActions()
  return (
    <DropdownMenuContent side={side} align="start" className="w-72">
      <DropdownMenuItem onSelect={() => run("go.project")}>
        {t("topBar.projectHome")}
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <CommandMenuItem action="project.new" />
      <CommandMenuItem action="project.open" />
      <CommandMenuItem action="project.import" />
    </DropdownMenuContent>
  )
}
