import type * as React from "react"

import { methodTone, Tag } from "@rawbyte/ui/components/tag"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"

/** An endpoint as the map knows it: method, path and parameters. */
export function SchemaDisplay({
  method,
  path,
  parameters,
}: {
  method: string
  path: string
  parameters: readonly {
    name: string
    place: string
    type: string
    isRequired: boolean
  }[]
}): React.ReactNode {
  const labels = useAiLabels()
  return (
    <div data-slot="schema-display" className="min-w-0 border text-xs/5">
      <div className="flex min-w-0 items-center gap-2 px-2 py-1">
        <Tag tone={methodTone(method)}>
          <UntrustedText text={method} limit={16} />
        </Tag>
        <span className="min-w-0 truncate">
          <UntrustedText text={path} hasTitle />
        </span>
      </div>
      <ul className="divide-y border-t empty:hidden">
        {parameters.map(({ name, place, type, isRequired }, index) => (
          <li
            key={index}
            className="flex min-w-0 items-baseline gap-3 px-2 py-0.5"
          >
            <span className="min-w-0 flex-1 truncate">
              <UntrustedText text={name} hasTitle />
            </span>
            <span className="min-w-0 shrink truncate text-2xs text-muted-foreground">
              <UntrustedText text={type} hasTitle />
            </span>
            <span className="w-12 shrink-0 text-2xs text-muted-foreground">
              {place}
            </span>
            <span className="w-14 shrink-0 text-right text-2xs">
              {isRequired && labels.required}
            </span>
          </li>
        ))}
      </ul>
    </div>
  )
}
