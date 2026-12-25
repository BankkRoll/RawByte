import * as React from "react"

import { Button } from "@rawbyte/ui/components/button"
import { Kbd } from "@rawbyte/ui/components/kbd"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@rawbyte/ui/components/tooltip"

type ActionButtonProps = Omit<
  React.ComponentProps<typeof Button>,
  "asChild" | "disabled"
> & {
  /** Names the action in the tooltip, and for assistive technology when `children` is an icon. */
  label: string
  /** The keys that run the same action, ready to display. */
  shortcut?: string | undefined
  /** Why the action cannot run now. The button stays focusable, so the reason can be read. */
  unavailable?: string | undefined
  tooltipSide?: React.ComponentProps<typeof TooltipContent>["side"]
}

/**
 * A button that explains itself: its name, its shortcut, and why it is unavailable.
 *
 * @example
 * <ActionButton label="Send" shortcut="Ctrl+Enter" unavailable={reason} onClick={send}>
 *   Send
 * </ActionButton>
 */
export function ActionButton({
  label,
  shortcut,
  unavailable,
  tooltipSide = "bottom",
  onClick,
  children,
  ...props
}: ActionButtonProps) {
  const reasonId = React.useId()
  const isUnavailable = unavailable !== undefined

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          aria-label={label}
          aria-disabled={isUnavailable || undefined}
          aria-describedby={isUnavailable ? reasonId : undefined}
          onClick={(event) => {
            if (isUnavailable) event.preventDefault()
            else onClick?.(event)
          }}
          {...props}
        >
          {children}
          {isUnavailable && (
            <span id={reasonId} hidden>
              {unavailable}
            </span>
          )}
        </Button>
      </TooltipTrigger>
      <TooltipContent side={tooltipSide} sideOffset={4}>
        <span className="flex flex-col gap-1">
          <span className="flex items-center gap-2">
            {label}
            {shortcut && <Kbd>{shortcut}</Kbd>}
          </span>
          {isUnavailable && <span>{unavailable}</span>}
        </span>
      </TooltipContent>
    </Tooltip>
  )
}
