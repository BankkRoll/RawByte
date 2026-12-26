import { WarningIcon, XIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { j } from "@/messages/projects"

import type { ProjectNotice as Notice } from "./store"

/**
 * Says below the top bar what went wrong with a project, on every screen, until it is dismissed.
 * What went well is only announced, because the screen shows it already.
 */
export function ProjectNotice({
  notice,
  onDismiss,
}: {
  notice: Notice | null
  onDismiss: () => void
}) {
  if (notice === null || notice.kind === "done") {
    return (
      <p role="status" className="sr-only">
        {notice && j(`done.${notice.change}`, { name: notice.name })}
      </p>
    )
  }
  const { title, text } = wordsOf(notice)
  return (
    <section
      aria-label={j("notice.label")}
      className="flex max-h-1/3 shrink-0 items-start gap-2 overflow-y-auto border-b px-(--pane-padding) py-2 text-xs/5"
    >
      <WarningIcon
        aria-hidden="true"
        className="mt-0.75 size-3.5 shrink-0 text-warning"
      />
      <div role="alert" className="min-w-0 flex-1 wrap-anywhere">
        <p className="font-medium">
          <UntrustedText text={title} />
        </p>
        <p className="text-muted-foreground">
          <UntrustedText text={text} />
        </p>
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={j("notice.dismiss")}
        onClick={onDismiss}
      >
        <XIcon />
      </Button>
    </section>
  )
}

function wordsOf(notice: Exclude<Notice, { kind: "done" }>) {
  const { name } = notice
  switch (notice.kind) {
    case "failed":
      return {
        title: j(`failed.${notice.change}`, { name }),
        text: [notice.reason, notice.next].filter(Boolean).join(" "),
      }
    case "warning":
      return { title: j("notice.warning", { name }), text: notice.text }
    case "lost":
      return { title: j("notice.lost", { name }), text: j("notice.lostText") }
  }
}
