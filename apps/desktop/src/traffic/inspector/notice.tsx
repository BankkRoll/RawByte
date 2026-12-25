import { InfoIcon, WarningIcon } from "@phosphor-icons/react"
import { cn } from "cn"

/** One line about what is shown or missing. */
export function Notice({
  children,
  isWarning = false,
}: {
  children: string
  isWarning?: boolean
}) {
  const NoticeIcon = isWarning ? WarningIcon : InfoIcon
  return (
    <p
      role="note"
      className="flex shrink-0 items-start gap-2 border-b bg-card px-2 py-1 text-2xs/4"
    >
      <NoticeIcon
        aria-hidden="true"
        className={cn(
          "mt-0.5 size-3 shrink-0",
          isWarning ? "text-warning" : "text-info"
        )}
      />
      <span className="min-w-0">{children}</span>
    </p>
  )
}
