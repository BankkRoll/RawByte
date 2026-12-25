import * as React from "react"
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@rawbyte/ui/components/command"
import { Kbd } from "@rawbyte/ui/components/kbd"

import { t } from "@/messages"

import { useActions } from "./action-context"
import { ACTION_GROUPS, ACTIONS, actionTitle, isActionId } from "./actions"

/** Finds and runs any action. Unavailable ones stay listed and say why. */
export function CommandPalette({
  isOpen,
  onOpenChange,
}: {
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
}) {
  const { run, reasonFor, shortcutFor } = useActions()
  const [highlighted, setHighlighted] = React.useState("")
  const reason = isActionId(highlighted) ? reasonFor(highlighted) : undefined

  return (
    <CommandDialog
      open={isOpen}
      onOpenChange={onOpenChange}
      title={t("palette.label")}
      description={t("palette.description")}
      className="sm:max-w-xl"
    >
      <Command
        label={t("palette.label")}
        value={highlighted}
        onValueChange={setHighlighted}
        loop
      >
        <CommandInput placeholder={t("palette.placeholder")} />
        <CommandList className="max-h-96">
          <CommandEmpty>{t("palette.empty")}</CommandEmpty>
          {ACTION_GROUPS.map((group) => (
            <CommandGroup key={group} heading={t(`group.${group}`)}>
              {ACTIONS.filter((action) => action.group === group).map(
                ({ id }) => {
                  const isUnavailable = reasonFor(id) !== undefined
                  const shortcut = shortcutFor(id)
                  return (
                    <CommandItem
                      key={id}
                      value={id}
                      keywords={[t(actionTitle(id)), t(`group.${group}`)]}
                      aria-disabled={isUnavailable || undefined}
                      onSelect={() => {
                        if (isUnavailable) return
                        onOpenChange(false)
                        run(id)
                      }}
                    >
                      <span
                        className={
                          isUnavailable
                            ? "truncate text-muted-foreground"
                            : "truncate"
                        }
                      >
                        {t(actionTitle(id))}
                      </span>
                      <span
                        data-slot="command-shortcut"
                        className="ml-auto flex shrink-0 items-center gap-2 text-2xs text-muted-foreground"
                      >
                        {isUnavailable && t("palette.unavailable")}
                        {shortcut && <Kbd>{shortcut}</Kbd>}
                      </span>
                    </CommandItem>
                  )
                }
              )}
            </CommandGroup>
          ))}
        </CommandList>
        <p
          role="status"
          className="flex min-h-10 items-center border-t px-3.5 py-1 text-2xs text-muted-foreground"
        >
          {reason ?? t("palette.hint")}
        </p>
      </Command>
    </CommandDialog>
  )
}
