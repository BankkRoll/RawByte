import {
  CaretDownIcon,
  CheckSquareOffsetIcon,
  DotsThreeIcon,
  type Icon,
  MagnifyingGlassIcon,
  RobotIcon,
  SidebarSimpleIcon,
  SquareSplitHorizontalIcon,
  SwapIcon,
  TargetIcon,
  UserIcon,
} from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Kbd } from "@rawbyte/ui/components/kbd"

import { useActions } from "@/actions/action-context"
import { CommandButton } from "@/actions/command-button"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { useAgent } from "@/agent/agent-context"
import { type MessageKey, t } from "@/messages"
import type { SettingsGroup } from "@/settings/groups"

import { BrandMark } from "./brand-mark"
import { StopButton } from "./stop-button"

type StatusItem = {
  id: string
  icon: Icon
  text: MessageKey
  label: MessageKey
  onOpen: () => void
}

/**
 * The project, its scope and every state that decides what may be sent.
 *
 * @param props.isNarrow Moves the status items into one menu. The stop button never moves.
 */
export function TopBar({
  isNarrow,
  onOpenSettings,
  onOpenApprovals,
}: {
  isNarrow: boolean
  onOpenSettings: (group: SettingsGroup) => void
  onOpenApprovals: () => void
}) {
  const { run, shortcutFor } = useActions()
  const waiting = useAgent()?.waiting ?? 0
  const status: StatusItem[] = [
    {
      id: "scope",
      icon: TargetIcon,
      text: "topBar.noScope",
      label: "topBar.openScope",
      onOpen: () => run("go.scope"),
    },
    {
      id: "proxy",
      icon: SwapIcon,
      text: "topBar.proxyOff",
      label: "topBar.openProxy",
      onOpen: () => onOpenSettings("proxy"),
    },
    {
      id: "identity",
      icon: UserIcon,
      text: "topBar.noIdentity",
      label: "topBar.openIdentities",
      onOpen: () => run("go.identities"),
    },
    {
      id: "model",
      icon: RobotIcon,
      text: "topBar.noModel",
      label: "topBar.openModel",
      onOpen: () => onOpenSettings("ai"),
    },
  ]

  return (
    <header
      aria-label={t("topBar.label")}
      className="@container/top flex h-11 shrink-0 items-center gap-1 border-b bg-sidebar pr-2"
    >
      <div className="flex w-12 shrink-0 items-center justify-center">
        <BrandMark />
      </div>
      <CommandButton action="view.rail" variant="ghost" size="icon">
        <SidebarSimpleIcon />
      </CommandButton>
      <ProjectMenu />
      <Divider />
      {isNarrow ? (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon" aria-label={t("topBar.more")}>
              <DotsThreeIcon weight="bold" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent className="w-48">
            {status.map(({ id, icon: ItemIcon, text, onOpen }) => (
              <DropdownMenuItem key={id} onSelect={onOpen}>
                <ItemIcon />
                {t(text)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : (
        status.map(({ id, icon: ItemIcon, text, label, onOpen }) => (
          <ActionButton
            key={id}
            label={`${t(text)}. ${t(label)}`}
            variant="ghost"
            className="text-muted-foreground"
            onClick={onOpen}
          >
            <ItemIcon />
            {t(text)}
          </ActionButton>
        ))
      )}
      <div className="ml-auto flex shrink-0 items-center gap-1">
        <Button
          variant="outline"
          className="w-(--control-height) justify-start px-1.5 text-muted-foreground @min-[1200px]/top:w-56"
          onClick={() => run("view.palette")}
        >
          <MagnifyingGlassIcon />
          <span className="sr-only text-left @min-[1200px]/top:not-sr-only @min-[1200px]/top:flex-1">
            {t("topBar.search")}
          </span>
          <Kbd
            aria-hidden="true"
            className="hidden @min-[1200px]/top:inline-flex"
          >
            {shortcutFor("view.palette")}
          </Kbd>
        </Button>
        <ActionButton
          label={`${
            waiting === 0
              ? t("topBar.approvals")
              : t("topBar.approvalsWaiting", { count: waiting })
          }. ${t("topBar.openApprovals")}`}
          variant="ghost"
          size={waiting === 0 ? "icon" : "default"}
          onClick={onOpenApprovals}
        >
          <CheckSquareOffsetIcon />
          {waiting > 0 && (
            <span className="text-warning tabular-nums">{waiting}</span>
          )}
        </ActionButton>
        <CommandButton action="view.agent" variant="ghost" size="icon">
          <SquareSplitHorizontalIcon />
        </CommandButton>
        <Divider />
        <StopButton isTrafficActive={false} />
      </div>
    </header>
  )
}

function Divider() {
  return <div aria-hidden="true" className="mx-1 h-4 w-px shrink-0 bg-border" />
}

function ProjectMenu() {
  const { run } = useActions()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" className="min-w-0 shrink">
          <span className="truncate">{t("topBar.noProject")}</span>
          <CaretDownIcon className="size-3" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-72">
        <DropdownMenuItem onSelect={() => run("go.project")}>
          {t("topBar.projectHome")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <CommandMenuItem action="project.new" />
        <CommandMenuItem action="project.open" />
        <CommandMenuItem action="project.import" />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
