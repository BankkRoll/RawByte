import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { cn } from "cn"

import { t } from "@/messages"

import type { Block, Reading } from "../format/reading"
import { Notice } from "./notice"

const LABELS = {
  link: "message.renderedLink",
  image: "message.renderedImage",
  field: "message.renderedField",
} as const

const STYLES: Readonly<Record<Block["kind"], string>> = {
  heading: "font-medium text-sm/6",
  text: "",
  item: "border-l-2 pl-2",
  code: "border bg-card p-2 whitespace-pre-wrap",
  link: "text-muted-foreground",
  field: "border border-dashed px-2 py-1",
  image: "border border-dashed px-2 py-1 text-muted-foreground",
}

/**
 * Shows the content of a page as text.
 *
 * SECURITY: There is no document, frame, link or picture of the page here. Every block is a plain
 * element with text in it.
 */
export function ReadingView({
  reading,
  label,
}: {
  reading: Reading
  label: string
}) {
  const { title, blocks, isCut } = reading
  return (
    <div className="flex size-full min-h-0 flex-col">
      <Notice>{t("message.renderedNotice")}</Notice>
      <div
        role="region"
        aria-label={label}
        tabIndex={0}
        className="min-h-0 flex-1 overflow-auto overscroll-contain p-3 text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        <div className="flex max-w-3xl flex-col gap-2">
          {title !== null && title !== "" && (
            <p className="border-b pb-1 text-base/6 font-medium wrap-anywhere">
              <UntrustedText text={title} limit={500} />
            </p>
          )}
          {blocks.map(({ kind, text }, index) => (
            <p
              key={index}
              className={cn(
                "wrap-anywhere [contain-intrinsic-size:auto_1.25rem] [content-visibility:auto]",
                STYLES[kind]
              )}
            >
              {kind in LABELS && (
                <span className="text-muted-foreground">
                  {t(LABELS[kind as keyof typeof LABELS])}{" "}
                </span>
              )}
              <UntrustedText text={text} limit={4_000} />
            </p>
          ))}
          {isCut && <p className="text-warning">{t("message.renderedCut")}</p>}
        </div>
      </div>
    </div>
  )
}
