import * as React from "react"
import { ArrowCounterClockwiseIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Button } from "@rawbyte/ui/components/button"

import { useActions } from "@/actions/action-context"
import {
  type Action,
  ACTION_GROUPS,
  type ActionId,
  ACTIONS,
  actionTitle,
  defaultChord,
} from "@/actions/actions"
import { rebind, type RebindResult } from "@/actions/bindings"
import { type Chord, chordOf, displayChord } from "@/actions/chords"
import { RECORDS_KEYS } from "@/actions/use-shortcuts"
import { t } from "@/messages"
import { PLATFORM } from "@/platform/platform"

function explain(
  result: Exclude<RebindResult, { status: "changed" }>,
  chord: Chord | null
): string {
  const shortcut = chord === null ? "" : displayChord(chord, PLATFORM)
  switch (result.status) {
    case "conflict":
      return t("shortcuts.conflict", {
        shortcut,
        action: t(actionTitle(result.with)),
      })
    case "reserved":
      return t("shortcuts.reserved", { shortcut })
    case "types-text":
      return t("shortcuts.typesText", { shortcut })
    case "required":
      return t("shortcuts.required")
  }
}

/** Every action with its shortcut, which can be recorded, removed and reset. */
export function ShortcutSettings() {
  const { bindings, setBindings } = useActions()
  const [recording, setRecording] = React.useState<ActionId | null>(null)
  const [problem, setProblem] = React.useState<{
    id: ActionId
    text: string
  } | null>(null)

  const apply = (action: Action, chord: Chord | null) => {
    const result = rebind(bindings, action, chord, PLATFORM)
    setRecording(null)
    if (result.status === "changed") {
      setBindings(result.bindings)
      setProblem(null)
    } else {
      setProblem({ id: action.id, text: explain(result, chord) })
    }
  }

  const record = (action: Action, event: React.KeyboardEvent) => {
    if (recording !== action.id) return
    if (event.key === "Tab") return
    event.preventDefault()
    event.stopPropagation()
    if (event.key === "Escape" && !event.ctrlKey && !event.metaKey) {
      setRecording(null)
      return
    }
    const chord = chordOf(event.nativeEvent, PLATFORM)
    if (chord === "Backspace") apply(action, null)
    else if (chord !== null) apply(action, chord)
  }

  return (
    <div className="flex flex-col gap-6 py-4">
      <p className="text-xs/5 text-muted-foreground">
        {t("shortcuts.explanation")}
      </p>
      {ACTION_GROUPS.map((group) => (
        <section key={group} aria-label={t(`group.${group}`)}>
          <h3 className="flex h-7 items-center border-b text-2xs font-medium text-muted-foreground">
            {t(`group.${group}`)}
          </h3>
          <ul>
            {ACTIONS.filter((action) => action.group === group).map(
              (action) => {
                const chord = bindings.get(action.id) ?? null
                const original = defaultChord(action, PLATFORM)
                const isRecording = recording === action.id
                const name = t(actionTitle(action.id))
                const shown =
                  chord === null
                    ? t("shortcuts.none")
                    : displayChord(chord, PLATFORM)
                return (
                  <li
                    key={action.id}
                    className="flex min-h-(--row-height) flex-wrap items-center gap-2 border-b py-0.5 text-xs"
                  >
                    <span className="min-w-0 flex-1 truncate">{name}</span>
                    <span
                      className={chord === original ? "invisible" : undefined}
                    >
                      <ActionButton
                        label={t("shortcuts.reset", { action: name })}
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => apply(action, original)}
                      >
                        <ArrowCounterClockwiseIcon />
                      </ActionButton>
                    </span>
                    <Button
                      variant="outline"
                      size="sm"
                      className="w-40 justify-center"
                      aria-label={t("shortcuts.change", {
                        action: name,
                        shortcut: shown,
                      })}
                      aria-pressed={isRecording}
                      {...(isRecording && { [RECORDS_KEYS]: "" })}
                      onClick={() => {
                        setProblem(null)
                        setRecording(isRecording ? null : action.id)
                      }}
                      onBlur={() => {
                        if (isRecording) setRecording(null)
                      }}
                      onKeyDown={(event) => record(action, event)}
                      onKeyUp={(event) => {
                        // Space and Enter would press the button again when released.
                        if (isRecording) event.preventDefault()
                      }}
                    >
                      {isRecording ? t("shortcuts.recording") : shown}
                    </Button>
                    {problem?.id === action.id && (
                      <p
                        role="alert"
                        className="w-full pb-1 text-2xs text-destructive"
                      >
                        {problem.text}
                      </p>
                    )}
                  </li>
                )
              }
            )}
          </ul>
        </section>
      ))}
    </div>
  )
}
