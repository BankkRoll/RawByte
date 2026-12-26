import * as React from "react"
import { Label } from "@rawbyte/ui/components/label"
import { Switch } from "@rawbyte/ui/components/switch"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"

import { type AppliedFix, type Draft, FIXES } from "./source"

/** One switch for each correction, with what it changes now. Raw mode switches all of them off. */
export function FixesBar({
  draft,
  applied,
  isReadOnly,
  onChange,
}: {
  draft: Draft
  /** What the engine would change now, or null while that is not known. */
  applied: readonly AppliedFix[] | null
  isReadOnly: boolean
  onChange: (change: Partial<Draft>) => void
}) {
  const id = React.useId()
  const { fixes, is_raw } = draft
  return (
    <section
      aria-label={r("fixes.label")}
      className="shrink-0 border-t bg-card px-2 py-1 text-2xs/4"
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <span className="flex h-6 items-center gap-2">
          <Switch
            id={`${id}-raw`}
            size="sm"
            checked={is_raw}
            disabled={isReadOnly}
            onCheckedChange={(isRaw) => onChange({ is_raw: isRaw })}
          />
          <Label htmlFor={`${id}-raw`} className="text-2xs">
            {r("fixes.raw")}
          </Label>
        </span>
        {!is_raw &&
          FIXES.map((fix) => (
            <span key={fix} className="flex h-6 items-center gap-2">
              <Switch
                id={`${id}-${fix}`}
                size="sm"
                checked={fixes[fix]}
                disabled={isReadOnly}
                onCheckedChange={(isOn) =>
                  onChange({ fixes: { ...fixes, [fix]: isOn } })
                }
              />
              <Label htmlFor={`${id}-${fix}`} className="text-2xs">
                {r(`fixes.${fix}`)}
              </Label>
            </span>
          ))}
      </div>
      {is_raw ? (
        <p className="pb-1 text-warning">
          {r("fixes.rawText")} {r("fixes.rawCaution")}
        </p>
      ) : (
        applied !== null && (
          <ul
            data-testid="applied-fixes"
            className="pb-1 text-muted-foreground"
          >
            {applied.length === 0 && <li>{r("fixes.none")}</li>}
            {applied.map((fix) => (
              <li key={fix.id} className="wrap-anywhere">
                {r(fix.before === null ? "fixes.adds" : "fixes.change", {
                  name: r(`fixes.${fix.id}`),
                  before: inert(fix.before ?? "", 100),
                  after: inert(fix.after, 100),
                })}
              </li>
            ))}
          </ul>
        )
      )}
    </section>
  )
}
