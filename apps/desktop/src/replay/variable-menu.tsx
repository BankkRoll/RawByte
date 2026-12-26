import * as React from "react"
import { BracketsCurlyIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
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
  PopoverAnchor,
  PopoverContent,
} from "@rawbyte/ui/components/popover"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"
import { useLoaded } from "@/traffic/use-loaded"

import type { KnownVariable, ReplaySource } from "./source"

const ORIGINS = [
  "environment",
  "identity",
  "response",
  "script",
  "generated",
] as const satisfies readonly KnownVariable["origin"][]

/** Lists the variables and puts the chosen one where the caret was. */
export function VariableMenu({
  source,
  unavailable,
  onInsert,
}: {
  source: ReplaySource
  unavailable: string | undefined
  onInsert: (text: string) => void
}) {
  const [isOpen, setIsOpen] = React.useState(false)
  const { value, error } = useLoaded(isOpen ? "variables" : null, (signal) =>
    source.variables(signal)
  )
  return (
    <Popover open={isOpen} onOpenChange={setIsOpen}>
      <PopoverAnchor asChild>
        <span className="inline-flex">
          <ActionButton
            label={r("variables.insert")}
            variant="ghost"
            size="icon-sm"
            unavailable={unavailable}
            aria-expanded={isOpen}
            // The press must not take the caret out of the field that gets the variable.
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => setIsOpen(!isOpen)}
          >
            <BracketsCurlyIcon />
          </ActionButton>
        </span>
      </PopoverAnchor>
      <PopoverContent
        align="end"
        aria-label={r("variables.insert")}
        className="w-80 max-w-[calc(100vw-1rem)] p-0"
        onCloseAutoFocus={(event) => event.preventDefault()}
      >
        <Command>
          <CommandInput placeholder={r("variables.search")} />
          <CommandList>
            {error !== null && (
              <p role="alert" className="p-2 text-destructive">
                {r("variables.failed", { reason: inert(error) })}
              </p>
            )}
            {value && <CommandEmpty>{r("variables.none")}</CommandEmpty>}
            {ORIGINS.map((origin) => {
              const group = value?.filter((known) => known.origin === origin)
              if (!group || group.length === 0) return null
              return (
                <CommandGroup key={origin} heading={r(`origin.${origin}`)}>
                  {group.map(({ name, is_secret, value: text }) => (
                    <CommandItem
                      key={name}
                      value={name}
                      onSelect={() => {
                        setIsOpen(false)
                        onInsert(`{{${name}}}`)
                      }}
                    >
                      <span className="min-w-0 flex-1 truncate">
                        {inert(name, 100)}
                      </span>
                      <span className="max-w-32 shrink-0 truncate text-2xs text-muted-foreground">
                        {is_secret
                          ? r("preview.secret")
                          : inert(text ?? "", 100)}
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )
            })}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  )
}
