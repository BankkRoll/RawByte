import * as React from "react"
import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "cn"

const tagVariants = cva(
  "inline-flex h-5 w-fit shrink-0 items-center gap-1 border border-current px-1 text-2xs font-medium whitespace-nowrap [&>svg]:size-3 [&>svg]:shrink-0",
  {
    variants: {
      tone: {
        neutral: "border-border text-muted-foreground",
        critical: "text-severity-critical",
        high: "text-severity-high",
        medium: "text-severity-medium",
        low: "text-severity-low",
        informational: "text-severity-info",
        success: "text-success",
        warning: "text-warning",
        info: "text-info",
        error: "text-destructive",
        "scope-in": "text-scope-in",
        "scope-out": "text-scope-out",
        "scope-expiring": "text-scope-expiring",
        "scope-expired": "text-scope-expired",
        "method-read": "text-method-read",
        "method-write": "text-method-write",
        "method-delete": "text-method-delete",
        "method-other": "text-method-other",
      },
    },
    defaultVariants: { tone: "neutral" },
  }
)

/** The meanings a {@link Tag} can carry. */
export type Tone = NonNullable<VariantProps<typeof tagVariants>["tone"]>

/**
 * A small label for severity, status, scope or method.
 *
 * Color never carries the meaning alone, so a tag always needs text.
 */
export function Tag({
  tone,
  className,
  children,
  ...props
}: Omit<React.ComponentProps<"span">, "children"> & {
  tone?: Tone
  children: React.ReactNode
}) {
  return (
    <span
      data-slot="tag"
      className={cn(tagVariants({ tone }), className)}
      {...props}
    >
      {children}
    </span>
  )
}

const METHOD_TONES: ReadonlyMap<string, Tone> = new Map([
  ["GET", "method-read"],
  ["HEAD", "method-read"],
  ["OPTIONS", "method-read"],
  ["POST", "method-write"],
  ["PUT", "method-write"],
  ["PATCH", "method-write"],
  ["DELETE", "method-delete"],
])

/**
 * Picks the color of an HTTP method. Methods are case-sensitive, so `get` counts as unknown.
 *
 * @param method The method exactly as sent.
 */
export function methodTone(method: string): Tone {
  return METHOD_TONES.get(method) ?? "method-other"
}
