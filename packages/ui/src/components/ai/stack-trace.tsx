import * as React from "react"

import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"
import { readStackTrace, type TraceLine } from "@rawbyte/ui/lib/stack-trace"

/**
 * A stack trace that a target or a script revealed.
 *
 * Frames of libraries are folded, because the target's own files are what matters.
 */
export function StackTrace({ text }: { text: string }) {
  const labels = useAiLabels()
  const [isOpen, setIsOpen] = React.useState(false)
  const lines = React.useMemo(() => readStackTrace(text), [text])
  const groups: TraceLine[][] = []
  for (const line of lines) {
    const last = groups.at(-1)
    if (last?.[0]?.isLibrary === line.isLibrary) last.push(line)
    else groups.push([line])
  }

  return (
    <div data-slot="stack-trace" className="relative min-w-0 border text-xs/5">
      <div className="absolute top-1 right-1">
        <CopyButton text={text} />
      </div>
      <ol className="max-h-80 overflow-auto py-1 pr-7">
        {groups.map((group, index) =>
          group[0]?.isLibrary === true && !isOpen ? (
            <li key={index} className="px-2">
              <Button
                variant="ghost"
                size="xs"
                className="text-muted-foreground"
                onClick={() => setIsOpen(true)}
              >
                {labels.libraryFrames(group.length)}
              </Button>
            </li>
          ) : (
            group.map((line, place) => (
              <li
                key={`${index}-${place}`}
                data-kind={line.kind}
                data-library={line.isLibrary || undefined}
                className="px-2 wrap-anywhere data-library:text-muted-foreground data-[kind=frame]:pl-6 data-[kind=message]:text-destructive"
              >
                <UntrustedText text={line.text.trim()} />
              </li>
            ))
          )
        )}
      </ol>
    </div>
  )
}
