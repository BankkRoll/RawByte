import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { moment } from "@/agent/format"
import { p } from "@/messages/permissions"

import type { PermissionRule } from "./source"

/** Every active rule, each with a button that ends it. */
export function RuleList({
  rules,
  now,
  onRevoke,
}: {
  rules: readonly PermissionRule[]
  now: number
  onRevoke: (rule: PermissionRule) => void
}) {
  if (rules.length === 0) {
    return (
      <p className="px-3 py-2 text-xs/5 text-muted-foreground">
        {p("rules.none")}
      </p>
    )
  }
  return (
    <ul className="divide-y">
      {rules.map((rule) => (
        <li key={rule.id} className="flex min-w-0 items-start gap-2 px-3 py-2">
          <span className="flex min-w-0 flex-1 flex-col text-xs/5 wrap-anywhere">
            <span>
              <UntrustedText text={rule.words} limit={Infinity} />
            </span>
            {rule.targets.length > 0 && (
              <span className="text-2xs text-muted-foreground">
                {p("rules.where")}
                {rule.targets.map((target, index) => (
                  <span key={index}>
                    {index > 0 && ", "}
                    <UntrustedText text={target.untrusted_content} />
                  </span>
                ))}
              </span>
            )}
            <span className="text-2xs text-muted-foreground">
              <UntrustedText
                limit={Infinity}
                text={[
                  p("rules.holder", {
                    holder: rule.holder.untrusted_content,
                  }),
                  rule.ends === null
                    ? p("rules.endsWithRun")
                    : p("rules.ends", { time: moment(rule.ends, now) }),
                  rule.max_uses === null
                    ? p("rules.uses", { count: rule.uses })
                    : p("rules.usesOf", {
                        used: rule.uses,
                        most: rule.max_uses,
                        left: Math.max(rule.max_uses - rule.uses, 0),
                      }),
                ].join(" \u00b7 ")}
              />
            </span>
          </span>
          <Button
            variant="destructive"
            size="sm"
            aria-label={p("rules.revokeLabel", { rule: inert(rule.words) })}
            onClick={() => onRevoke(rule)}
          >
            {p("rules.revoke")}
          </Button>
        </li>
      ))}
    </ul>
  )
}
