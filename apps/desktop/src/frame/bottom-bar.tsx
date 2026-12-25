import { PlugsIcon } from "@phosphor-icons/react"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@rawbyte/ui/components/tooltip"

import { t } from "@/messages"

const VALUES = [
  "bottomBar.jobs",
  "bottomBar.rate",
  "bottomBar.callbacks",
  "bottomBar.storage",
] as const

/**
 * Jobs, request rate, callbacks, storage and errors, or the plain fact that nobody knows them.
 *
 * @param props.isNarrow Lets the keyboard scroll the values, which no longer fit.
 */
export function BottomBar({ isNarrow }: { isNarrow: boolean }) {
  return (
    <footer
      aria-label={t("bottomBar.label")}
      className="flex h-6.5 shrink-0 items-center overflow-hidden border-t bg-sidebar text-2xs whitespace-nowrap text-muted-foreground"
    >
      <Tooltip>
        <TooltipTrigger className="flex h-full shrink-0 items-center gap-1.5 border-r px-3 text-warning outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset">
          <PlugsIcon className="size-3" />
          {t("engine.disconnected")}
        </TooltipTrigger>
        <TooltipContent side="top" align="start" sideOffset={4}>
          {t("engine.explanation")}
        </TooltipContent>
      </Tooltip>
      <dl
        tabIndex={isNarrow ? 0 : undefined}
        className="no-scrollbar flex h-full min-w-0 flex-1 items-center overflow-x-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        {VALUES.map((key) => (
          <div
            key={key}
            className="flex h-full shrink-0 items-center gap-1.5 px-3"
          >
            <dt>{t(key)}</dt>
            <dd className="text-foreground">{t("bottomBar.unknown")}</dd>
          </div>
        ))}
        <div className="ml-auto flex h-full shrink-0 items-center gap-1.5 px-3">
          <dt>{t("bottomBar.errors")}</dt>
          <dd className="text-foreground">{t("bottomBar.unknown")}</dd>
        </div>
      </dl>
    </footer>
  )
}
