import type * as React from "react"
import { CheckIcon, MinusIcon, XIcon } from "@phosphor-icons/react"
import { cn } from "cn"

/** How one check ended. */
export type CheckResult = "passed" | "failed" | "skipped"

const LOOK = {
  passed: { icon: CheckIcon, tone: "text-success" },
  failed: { icon: XIcon, tone: "text-destructive" },
  skipped: { icon: MinusIcon, tone: "text-muted-foreground" },
} as const

/**
 * Results of several checks, such as the steps of a clean replay.
 *
 * @param props.summary Such as "3 passed, 1 failed".
 */
export function TestResults({
  summary,
  checks,
}: {
  summary: string
  checks: readonly {
    name: string
    result: CheckResult
    resultName: string
    duration?: string | undefined
    detail?: React.ReactNode
  }[]
}) {
  return (
    <div data-slot="test-results" className="min-w-0 border text-xs/5">
      <p className="border-b bg-muted/40 px-2 py-1 text-2xs text-muted-foreground">
        {summary}
      </p>
      <ul className="divide-y">
        {checks.map(({ name, result, resultName, duration, detail }, index) => {
          const { icon: ResultIcon, tone } = LOOK[result]
          return (
            <li key={index} className="flex min-w-0 gap-2 px-2 py-1">
              <span className="flex h-5 items-center">
                <ResultIcon
                  aria-hidden="true"
                  className={cn("size-3.5", tone)}
                />
              </span>
              <span className="flex min-w-0 flex-1 flex-col wrap-anywhere">
                <span>
                  <span className="sr-only">{resultName}: </span>
                  {name}
                </span>
                {detail !== undefined && (
                  <span className="text-2xs text-muted-foreground">
                    {detail}
                  </span>
                )}
              </span>
              {duration !== undefined && (
                <span className="shrink-0 text-2xs/5 text-muted-foreground tabular-nums">
                  {duration}
                </span>
              )}
            </li>
          )
        })}
      </ul>
    </div>
  )
}
