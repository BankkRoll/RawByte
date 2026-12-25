import type * as React from "react"
import { CaretDownIcon } from "@phosphor-icons/react"

import { Button } from "@rawbyte/ui/components/button"
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@rawbyte/ui/components/command"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@rawbyte/ui/components/popover"

/** One model in the list. */
export type SelectableModel = {
  /** Unique over all groups. */
  key: string
  name: React.ReactNode
  /** Text that the search looks through. */
  search: string
  /** Facts that somebody stated, such as `128K context`. Nothing is written about the others. */
  facts: readonly string[]
}

/** Models that run at one place. */
export type ModelGroup = {
  id: string
  title: React.ReactNode
  /** Why its models cannot be chosen, and what to do. */
  notice?: React.ReactNode
  models: readonly SelectableModel[]
}

/**
 * Chooses a model from groups, with a search.
 *
 * @param props.header Stands above the list, such as the local-only switch.
 * @param props.footer Stands below the list, such as the options of the chosen model.
 */
export function ModelSelector({
  isOpen,
  onOpenChange,
  label,
  current,
  chosen,
  groups,
  searchLabel,
  emptyText,
  header,
  footer,
  onChoose,
}: {
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
  label: string
  /** What the button shows. */
  current: React.ReactNode
  chosen: string | null
  groups: readonly ModelGroup[]
  searchLabel: string
  emptyText: string
  header?: React.ReactNode
  footer?: React.ReactNode
  onChoose: (key: string) => void
}) {
  const usable = groups.filter(({ models }) => models.length > 0)
  const unusable = groups.filter(({ models }) => models.length === 0)
  return (
    <Popover open={isOpen} onOpenChange={onOpenChange}>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="sm"
          aria-label={label}
          className="max-w-48 min-w-0 shrink"
        >
          <span className="min-w-0 truncate">{current}</span>
          <CaretDownIcon />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        side="top"
        className="max-h-(--radix-popover-content-available-height) w-96 max-w-[calc(100vw-1rem)] gap-0 overflow-hidden p-0"
      >
        {header}
        <Command
          label={label}
          className="min-h-0 p-0"
          defaultValue={chosen ?? ""}
        >
          <CommandInput placeholder={searchLabel} aria-label={searchLabel} />
          <div className="max-h-72 min-h-24 overflow-y-auto">
            <CommandList className="max-h-none overflow-visible">
              <CommandEmpty>{emptyText}</CommandEmpty>
              {usable.map(({ id, title, notice, models }) => (
                <CommandGroup key={id} heading={title}>
                  {notice !== undefined && (
                    <div className="px-2.5 pb-1.5 text-2xs text-muted-foreground">
                      {notice}
                    </div>
                  )}
                  {models.map(({ key, name, search, facts }) => (
                    <CommandItem
                      key={key}
                      value={key}
                      keywords={[search]}
                      data-checked={key === chosen}
                      className="items-start"
                      onSelect={() => onChoose(key)}
                    >
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="truncate">{name}</span>
                        <span className="text-2xs text-muted-foreground">
                          {facts.join(" \u00b7 ")}
                        </span>
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              ))}
            </CommandList>
            {/* A list of choices may hold nothing but choices, so the others stand below it. */}
            {unusable.map(({ id, title, notice }) => (
              <div key={id} className="px-3.5 py-2 text-xs/5">
                <h3>{title}</h3>
                <div className="text-2xs text-muted-foreground">{notice}</div>
              </div>
            ))}
          </div>
        </Command>
        {footer}
      </PopoverContent>
    </Popover>
  )
}
