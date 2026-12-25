import * as React from "react"
import { ActionButton } from "@rawbyte/ui/components/action-button"

import { t } from "@/messages"

import { useActions } from "./action-context"
import { type ActionId, actionTitle } from "./actions"

/**
 * A button for one entry of the action list. Its name, shortcut, reason and effect all come from
 * there.
 *
 * @param props.children Replaces the action's name, for example with an icon.
 */
export function CommandButton({
  action,
  children,
  ...props
}: { action: ActionId } & Omit<
  React.ComponentProps<typeof ActionButton>,
  "label" | "shortcut" | "unavailable" | "onClick"
>) {
  const { run, reasonFor, shortcutFor } = useActions()
  const label = t(actionTitle(action))
  return (
    <ActionButton
      label={label}
      shortcut={shortcutFor(action)}
      unavailable={reasonFor(action)}
      onClick={() => run(action)}
      {...props}
    >
      {children ?? label}
    </ActionButton>
  )
}
