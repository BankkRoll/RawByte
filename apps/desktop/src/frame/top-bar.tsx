import {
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
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Kbd } from "@rawbyte/ui/components/kbd"
import { cn } from "cn"

import { useActions } from "@/actions/action-context"
import { CommandButton } from "@/actions/command-button"
import { useAgent } from "@/agent/agent-context"
import { proxyWords } from "@/capture/capture-bar"
import { useCapture, useCaptureView } from "@/capture/capture-context"
import { t } from "@/messages"
import type { SettingsGroup } from "@/settings/groups"

import { BrandMark } from "./brand-mark"
import { TopBarProjectMenu } from "./project-menu"
import { StopButton } from "./stop-button"

type StatusItem = {
  id: string
  icon: Icon
  text: string
  /** Its whole name with what a press does. */
  label: string
  isOn?: boolean
  onOpen: () => void
}

/**
 * The button of the sidebar and every state that decides what may be sent.
 *
 * @param props.isNarrow Moves the status items into one menu. The stop button never moves.
 * @param props.sidebar What stands below: names, icons only, or nothing.
 * @param props.isSidebarOpen Whether the areas are visible with their names.
 */
export function TopBar({
  isNarrow,
  sidebar,
  isSidebarOpen,
  onOpenSettings,
  onOpenApprovals,
}: {
  isNarrow: boolean
  sidebar: "names" | "icons" | "hidden"
  isSidebarOpen: boolean
  onOpenSettings: (group: SettingsGroup) => void
  onOpenApprovals: () => void
}) {
  const { run, shortcutFor } = useActions()
  const waiting = useAgent()?.waitingItems.length ?? 0
  const capture = useCaptureView(useCapture())
  const proxy = proxyWords(capture)
  const status: StatusItem[] = [
    {
      id: "scope",
      icon: TargetIcon,
      text: t("topBar.noScope"),
      label: `${t("topBar.noScope")}. ${t("topBar.openScope")}`,
      onOpen: () => run("go.scope"),
    },
    {
      id: "proxy",
      icon: SwapIcon,
      text: proxy.text,
      label: `${proxy.label}. ${t("topBar.openProxy")}`,
      isOn: proxy.isOn,
      onOpen: () => onOpenSettings("proxy"),
    },
    {
      id: "identity",
      icon: UserIcon,
      text: t("topBar.noIdentity"),
      label: `${t("topBar.noIdentity")}. ${t("topBar.openIdentities")}`,
      onOpen: () => run("go.identities"),
    },
    {
      id: "model",
      icon: RobotIcon,
      text: t("topBar.noModel"),
      label: `${t("topBar.noModel")}. ${t("topBar.openModel")}`,
      onOpen: () => onOpenSettings("ai"),
    },
  ]

  return (
    <header
      aria-label={t("topBar.label")}
      className="@container/top flex h-11 shrink-0 items-center gap-1 border-b bg-sidebar pr-2"
    >
      {/* The button stays the same element on both sides of the line, so that it keeps the focus. */}
      <div className="relative flex h-full shrink-0 items-center">
        <div className="flex w-12 shrink-0 justify-center">
          <BrandMark />
        </div>
        <div
          className={cn(
            "flex",
            sidebar === "names" ? "w-38 justify-end pr-2" : "pl-1"
          )}
        >
          <CommandButton
            action="view.rail"
            variant="ghost"
            size="icon"
            aria-expanded={isSidebarOpen}
          >
            <SidebarSimpleIcon />
          </CommandButton>
        </div>
        <div
          aria-hidden="true"
          className={cn(
            "absolute inset-y-0 w-px bg-border",
            sidebar === "names" ? "right-0" : "left-[47px]"
          )}
        />
      </div>
      {sidebar === "hidden" && !isNarrow && (
        <>
          <TopBarProjectMenu />
          <Divider />
        </>
      )}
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
                {text}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : (
        status.map(({ id, icon: ItemIcon, text, label, isOn, onOpen }) => (
          <ActionButton
            key={id}
            label={label}
            variant="ghost"
            className={cn(!isOn && "text-muted-foreground")}
            onClick={onOpen}
          >
            <ItemIcon />
            {text}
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
        <StopButton
          isTrafficActive={capture !== null && proxy.isOn && !capture.isStopped}
        />
      </div>
    </header>
  )
}

function Divider() {
  return <div aria-hidden="true" className="mx-1 h-4 w-px shrink-0 bg-border" />
}
