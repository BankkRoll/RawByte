import {
  ContextMenuItem,
  ContextMenuShortcut,
} from "@rawbyte/ui/components/context-menu"
import {
  DropdownMenuItem,
  DropdownMenuShortcut,
} from "@rawbyte/ui/components/dropdown-menu"

import { t } from "@/messages"

import { useActions } from "./action-context"
import { type ActionId, actionTitle } from "./actions"

const PARTS = {
  dropdown: [DropdownMenuItem, DropdownMenuShortcut],
  context: [ContextMenuItem, ContextMenuShortcut],
} as const

/**
 * A menu entry for one action. An unavailable one stays readable and shows its reason, instead of
 * only looking gray.
 *
 * @param props.menu The kind of menu that holds the entry.
 */
export function CommandMenuItem({
  action,
  menu = "dropdown",
}: {
  action: ActionId
  menu?: keyof typeof PARTS
}) {
  const { run, reasonFor, shortcutFor } = useActions()
  const reason = reasonFor(action)
  const shortcut = shortcutFor(action)
  const [Item, Shortcut] = PARTS[menu]
  return (
    <Item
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
      {shortcut && <Shortcut>{shortcut}</Shortcut>}
    </Item>
  )
}
