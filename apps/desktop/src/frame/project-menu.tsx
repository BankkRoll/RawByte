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
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { useActions } from "@/actions/action-context"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { t } from "@/messages"
import { useProjects } from "@/projects/projects-context"

/** The name of the open project. Hidden characters in it are written out. */
function useProjectName(): string {
  const open = useProjects()?.state.open
  return open ? inert(open.name) : t("topBar.noProject")
}

/** The open project as the first row of the sidebar. */
export function SidebarProjectMenu({ hasLabels }: { hasLabels: boolean }) {
  const name = useProjectName()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <SidebarMenuButton
          tooltip={name}
          aria-label={t("rail.project", { name })}
          className="h-full px-4 font-medium group-data-[collapsible=icon]:size-full! group-data-[collapsible=icon]:px-4! focus-visible:ring-inset"
        >
          <FolderSimpleIcon />
          {hasLabels && (
            <>
              <span className="min-w-0 flex-1 truncate">{name}</span>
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
  const name = useProjectName()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          title={name}
          aria-label={t("rail.project", { name })}
          className="max-w-56 min-w-0 shrink"
        >
          <span className="truncate">{name}</span>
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
      <DropdownMenuSeparator />
      <CommandMenuItem action="project.close" />
    </DropdownMenuContent>
  )
}
