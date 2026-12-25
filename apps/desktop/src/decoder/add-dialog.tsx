import * as React from "react"
import { Badge } from "@rawbyte/ui/components/badge"
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@rawbyte/ui/components/command"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { d } from "@/messages/decoder"

import { groupName, nameOf } from "./describe"
import type { Transform } from "./source"

/** The order of the groups that this release knows. Others follow. */
const GROUPS = [
  "encoding",
  "compression",
  "structured_data",
  "text",
  "time_and_identity",
  "hash_and_signature",
  "encryption",
  "custom",
]

/** Finds a transform in the list of the engine. */
export function AddDialog({
  transforms,
  onAdd,
  onClose,
}: {
  transforms: readonly Transform[]
  onAdd: (transform: string) => void
  onClose: () => void
}) {
  const groups = React.useMemo(() => {
    const names = new Set(transforms.map(({ group }) => group))
    return [
      ...GROUPS.filter((group) => names.has(group)),
      ...[...names].filter((group) => !GROUPS.includes(group)),
    ]
  }, [transforms])
  return (
    <CommandDialog
      open
      onOpenChange={(isOpen) => !isOpen && onClose()}
      title={d("add.title")}
      description={d("add.description")}
      className="sm:max-w-xl"
    >
      <Command label={d("add.title")} loop>
        <CommandInput placeholder={d("add.placeholder")} />
        <CommandList className="max-h-96">
          <CommandEmpty>{d("add.empty")}</CommandEmpty>
          {groups.map((group) => (
            <CommandGroup key={group} heading={groupName(group)}>
              {transforms
                .filter((transform) => transform.group === group)
                .map(({ name, aliases, summary, legacy }) => (
                  <CommandItem
                    key={name}
                    value={name}
                    keywords={[nameOf(name), ...aliases, summary]}
                    onSelect={() => onAdd(name)}
                  >
                    <span className="flex min-w-0 flex-col">
                      <span className="truncate font-medium">
                        {nameOf(name)}
                      </span>
                      <span className="truncate text-2xs/4 text-muted-foreground">
                        {inert(summary, 200)}
                      </span>
                    </span>
                    {legacy !== null && (
                      <Badge variant="outline" className="ml-auto">
                        {d("steps.legacy")}
                      </Badge>
                    )}
                  </CommandItem>
                ))}
            </CommandGroup>
          ))}
        </CommandList>
      </Command>
    </CommandDialog>
  )
}
