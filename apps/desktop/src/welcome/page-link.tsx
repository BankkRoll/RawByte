import * as React from "react"
import { ArrowUpRightIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"

import { w } from "@/messages/welcome"
import {
  openPage,
  opensThroughShell,
  type PageName,
  PAGES,
} from "@/platform/pages"

/** A link to a page of the website. When no browser opens, it shows the address to copy. */
export function PageLink({ page, note }: { page: PageName; note?: string }) {
  const [hasFailed, setHasFailed] = React.useState(false)
  const [copied, setCopied] = React.useState<"yes" | "no" | null>(null)
  const name = w(`page.${page}`)
  const address = PAGES[page]

  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4">
        <a
          href={address}
          target="_blank"
          rel="noreferrer"
          aria-label={w("page.outside", { name })}
          className="inline-flex items-center gap-1 text-xs/5 text-link underline underline-offset-4 outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={(event) => {
            if (!opensThroughShell) return
            event.preventDefault()
            openPage(page).then(
              () => setHasFailed(false),
              () => setHasFailed(true)
            )
          }}
        >
          {name}
          <ArrowUpRightIcon aria-hidden="true" className="size-3" />
        </a>
        {note && <span className="text-2xs text-muted-foreground">{note}</span>}
      </div>
      <div role="status">
        {hasFailed && (
          <div className="flex flex-col items-start gap-2 border p-3 text-xs/5">
            <p>{w("page.notOpened")}</p>
            <p className="break-all select-text">{address}</p>
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                navigator.clipboard.writeText(address).then(
                  () => setCopied("yes"),
                  () => setCopied("no")
                )
              }}
            >
              {copied === null
                ? w("page.copy")
                : w(copied === "yes" ? "page.copied" : "page.copyFailed")}
            </Button>
          </div>
        )}
      </div>
    </div>
  )
}
