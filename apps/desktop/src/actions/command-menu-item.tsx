import {
  DropdownMenuItem,
  DropdownMenuShortcut,
} from "@rawbyte/ui/components/dropdown-menu"

import { t } from "@/messages"

import { useActions } from "./action-context"
import { type ActionId, actionTitle } from "./actions"

/**
 * A menu entry for one action. An unavailable one stays readable and shows its reason, instead of
 * only looking gray.
 */
export function CommandMenuItem({ action }: { action: ActionId }) {
  const { run, reasonFor, shortcutFor } = useActions()
  const reason = reasonFor(action)
  const shortcut = shortcutFor(action)
  return (
    <DropdownMenuItem
      aria-disabled={reason !== undefined || undefined}
      onSelect={(event) => {
        if (reason === undefined) run(action)
        else event.preventDefault()
      }}
    >
      <span className="flex min-w-0 flex-col">
        <span className={reason && "text-muted-foreground"}>
          {t(actionTitle(action))}
        </span>
        {reason && (
          <span className="max-w-64 text-2xs text-muted-foreground">
            {reason}
          </span>
        )}
      </span>
      {shortcut && <DropdownMenuShortcut>{shortcut}</DropdownMenuShortcut>}
    </DropdownMenuItem>
  )
}
