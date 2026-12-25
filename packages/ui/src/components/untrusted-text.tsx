import * as React from "react"
import { cn } from "cn"

import { inert, piecesOf } from "@rawbyte/ui/lib/untrusted-text"

/** Long enough for any cell or line. The full value belongs in the message viewer. */
const LIMIT = 1_000

/**
 * Shows text from a target.
 *
 * It is always plain text. Characters appear in the order in which they were sent, and those that
 * are invisible or would move others appear as labels.
 *
 * @param props.text The text exactly as received.
 * @param props.limit Longest part to show.
 */
export const UntrustedText = React.memo(function UntrustedText({
  text,
  limit = LIMIT,
  hasTitle = false,
  className,
}: {
  text: string
  limit?: number
  /** Adds a tooltip with the longer text, for places that cut it off. */
  hasTitle?: boolean
  className?: string
}) {
  const { pieces, isCut } = piecesOf(text, limit)
  return (
    <bdi
      dir="ltr"
      data-slot="untrusted-text"
      title={hasTitle ? inert(text) : undefined}
      className={cn("[unicode-bidi:isolate-override]", className)}
    >
      {pieces.map((piece, index) =>
        piece.isMark ? (
          <span key={index} data-mark="" className="bg-muted text-warning">
            {piece.text}
          </span>
        ) : (
          piece.text
        )
      )}
      {isCut && "\u2026"}
    </bdi>
  )
})
