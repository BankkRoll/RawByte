import type * as React from "react"

import { Button } from "@rawbyte/ui/components/button"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@rawbyte/ui/components/popover"

/** From here on the bar warns that room is running out. */
const NEARLY_FULL = 0.85

/**
 * How full the model's memory is, with the details behind a press.
 *
 * @param props.share From 0 to 1, or null when the size is unknown.
 * @param props.text Short text beside the bar, such as `42%`.
 * @param props.label Full sentence for assistive technology.
 */
export function Context({
  share,
  text,
  label,
  children,
}: {
  share: number | null
  text: string
  label: string
  children: React.ReactNode
}) {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="sm"
          aria-label={label}
          className="font-normal text-muted-foreground tabular-nums"
        >
          {share !== null && (
            <span
              aria-hidden="true"
              className="flex h-1 w-6 bg-muted-foreground/30"
            >
              <span
                data-full={share >= NEARLY_FULL || undefined}
                className="h-full bg-foreground data-full:bg-warning"
                style={{ width: `${Math.min(share, 1) * 100}%` }}
              />
            </span>
          )}
          {text}
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        side="top"
        className="max-h-(--radix-popover-content-available-height) w-80 max-w-[calc(100vw-1rem)] gap-3 overflow-y-auto"
      >
        {children}
      </PopoverContent>
    </Popover>
  )
}
