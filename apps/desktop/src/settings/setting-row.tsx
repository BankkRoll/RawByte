import * as React from "react"
import { ArrowCounterClockwiseIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"

import { t } from "@/messages"

/** One setting: name, explanation, control, default, source and reset. */
export function SettingRow({
  name,
  explanation,
  defaultValue,
  isDefault,
  onReset,
  children,
}: {
  name: string
  explanation: string
  /** The built-in value, as the person reads it. */
  defaultValue: string
  isDefault: boolean
  onReset: () => void
  /** The control. It receives the ids of its name and explanation. */
  children: (labels: {
    "aria-labelledby": string
    "aria-describedby": string
  }) => React.ReactNode
}) {
  const id = React.useId()
  return (
    <div className="flex flex-col gap-2 border-b py-4 last:border-b-0">
      <h3 id={`${id}-name`} className="text-sm font-medium">
        {name}
      </h3>
      <p id={`${id}-text`} className="text-xs/5 text-muted-foreground">
        {explanation}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        {children({
          "aria-labelledby": `${id}-name`,
          "aria-describedby": `${id}-text`,
        })}
        <span className={isDefault ? "invisible" : undefined}>
          <ActionButton
            label={t("settings.reset", { name })}
            variant="ghost"
            size="icon"
            onClick={onReset}
          >
            <ArrowCounterClockwiseIcon />
          </ActionButton>
        </span>
      </div>
      <p className="flex flex-wrap gap-x-4 text-2xs text-muted-foreground">
        <span>{t("settings.default", { value: defaultValue })}</span>
        <span>
          {t("settings.source", {
            value: t(
              isDefault ? "settings.sourceBuiltIn" : "settings.sourceGlobal"
            ),
          })}
        </span>
      </p>
    </div>
  )
}
