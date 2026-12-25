import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"

import { t } from "@/messages"
import { DEFAULT_APPEARANCE } from "@/platform/appearance"

import { useAppearance } from "./appearance-context"
import { SettingRow } from "./setting-row"

const THEMES = ["dark", "light", "system"] as const
const DENSITIES = ["compact", "comfortable"] as const

/** Theme and density. Both apply and save at once. */
export function AppearanceSettings() {
  const { appearance, change, hasSaveFailed } = useAppearance()

  return (
    <>
      {hasSaveFailed && (
        <div
          role="alert"
          className="mt-4 border border-destructive p-3 text-xs/5"
        >
          <p className="font-medium text-destructive">
            {t("settings.saveFailedTitle")}
          </p>
          <p>{t("settings.saveFailed")}</p>
        </div>
      )}
      <SettingRow
        name={t("settings.theme")}
        explanation={t("settings.theme.explanation")}
        defaultValue={t(`settings.theme.${DEFAULT_APPEARANCE.theme}`)}
        isDefault={appearance.theme === DEFAULT_APPEARANCE.theme}
        onReset={() => change({ theme: DEFAULT_APPEARANCE.theme })}
      >
        {(labels) => (
          <Choice
            {...labels}
            values={THEMES}
            value={appearance.theme}
            label={(theme) => t(`settings.theme.${theme}`)}
            onChange={(theme) => change({ theme })}
          />
        )}
      </SettingRow>
      <SettingRow
        name={t("settings.density")}
        explanation={t("settings.density.explanation")}
        defaultValue={t(`settings.density.${DEFAULT_APPEARANCE.density}`)}
        isDefault={appearance.density === DEFAULT_APPEARANCE.density}
        onReset={() => change({ density: DEFAULT_APPEARANCE.density })}
      >
        {(labels) => (
          <Choice
            {...labels}
            values={DENSITIES}
            value={appearance.density}
            label={(density) => t(`settings.density.${density}`)}
            onChange={(density) => change({ density })}
          />
        )}
      </SettingRow>
    </>
  )
}

function Choice<Value extends string>({
  values,
  value,
  label,
  onChange,
  ...labels
}: {
  values: readonly Value[]
  value: Value
  label: (value: Value) => string
  onChange: (value: Value) => void
  "aria-labelledby": string
  "aria-describedby": string
}) {
  return (
    <ToggleGroup
      type="single"
      variant="outline"
      spacing={0}
      value={value}
      onValueChange={(next) => {
        const known = values.find((candidate) => candidate === next)
        if (known !== undefined) onChange(known)
      }}
      {...labels}
    >
      {values.map((option) => (
        <ToggleGroupItem key={option} value={option}>
          {label(option)}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
