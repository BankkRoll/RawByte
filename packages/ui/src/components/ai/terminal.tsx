import * as React from "react"
import { TerminalWindowIcon } from "@phosphor-icons/react"
import { cn } from "cn"

import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"
import { withoutColors } from "@rawbyte/ui/lib/terminal"

/**
 * What a command line tool printed.
 *
 * Color codes are taken out. Every other control code stays visible as a label, because it could
 * rewrite what was printed before it.
 */
export function Terminal({
  command,
  text,
  exitCode,
}: {
  command: string
  text: string
  /** Null while it runs. */
  exitCode: number | null
}) {
  const labels = useAiLabels()
  const plain = React.useMemo(() => withoutColors(text), [text])
  return (
    <SafeCode
      text={plain}
      className="bg-sidebar"
      title={
        <span className="flex min-w-0 items-center gap-1.5">
          <TerminalWindowIcon aria-hidden="true" />
          <span className="truncate">
            <UntrustedText text={command} hasTitle />
          </span>
        </span>
      }
      actions={
        exitCode !== null && (
          <span
            className={cn(
              "text-2xs",
              exitCode === 0 ? "text-muted-foreground" : "text-destructive"
            )}
          >
            {labels.exitCode(exitCode)}
          </span>
        )
      }
    />
  )
}
