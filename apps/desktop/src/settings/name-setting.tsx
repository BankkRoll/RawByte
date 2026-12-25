import * as React from "react"
import { Input } from "@rawbyte/ui/components/input"

import { t } from "@/messages"
import { w } from "@/messages/welcome"
import { personName, savePersonName } from "@/welcome/person"
import { MAX_NAME } from "@/welcome/state"

import { SettingRow } from "./setting-row"

/** What the AI calls the person. It is saved with Enter or when the field loses the focus. */
export function NameSetting() {
  const [saved, setSaved] = React.useState(() => personName() ?? "")
  const [draft, setDraft] = React.useState(saved)
  const [notice, setNotice] = React.useState<"saved" | "failed" | null>(null)

  const save = async (name: string) => {
    if (name === saved && notice !== "failed") return
    try {
      const stored = await savePersonName(name)
      setSaved(stored)
      setDraft(stored)
      setNotice("saved")
    } catch {
      setNotice("failed")
    }
  }

  return (
    <SettingRow
      name={w("ready.name")}
      explanation={w("you.nameText")}
      defaultValue={w("ready.noName")}
      isDefault={saved === ""}
      onReset={() => void save("")}
    >
      {(labels) => (
        <form
          className="flex flex-wrap items-center gap-3"
          onSubmit={(event) => {
            event.preventDefault()
            void save(draft)
          }}
        >
          <Input
            {...labels}
            className="w-72 max-w-full"
            value={draft}
            maxLength={MAX_NAME}
            autoComplete="off"
            spellCheck={false}
            placeholder={w("you.namePlaceholder")}
            onChange={(event) => {
              setDraft(event.target.value)
              setNotice(null)
            }}
            onBlur={() => void save(draft)}
          />
          <span role="status" className="text-xs/5">
            {notice === "saved" && t("settings.saved")}
            {notice === "failed" && (
              <span className="text-destructive">{t("settings.notSaved")}</span>
            )}
          </span>
        </form>
      )}
    </SettingRow>
  )
}
