import * as React from "react"
import { PlusIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { d } from "@/messages/decoder"
import { useLoaded } from "@/traffic/use-loaded"

import { useDecoderState } from "./decoder-context"
import { nameOf } from "./describe"
import type { DecoderStore } from "./store"

const CONFIDENCES = ["high", "medium", "low"] as const

/** The id of the heading, which gets the focus when someone asks for the formats. */
export const GUESSES_ID = "decoder-guesses"

/**
 * Lists the formats that the current output may have.
 *
 * Nothing here is applied by itself. Each guess says how strong it is and what it is based on.
 */
export function Guesses({ store }: { store: DecoderStore }) {
  const { input, steps, results, isRunning } = useDecoderState(store)
  const [names] = React.useState(() => new NameSource())
  const last = store.lastOutput()
  const result = last === null ? null : store.resultOf(last)
  const isWhole = results.every(
    ({ status }) => status === "done" || status === "off"
  )
  const isInput = last === null
  const bytes = result?.bytes ?? input
  const { value, error, isLoading } = useLoaded(
    isRunning || !isWhole || bytes.length === 0 ? null : names.of(bytes),
    (signal) => store.source.suggest(bytes, signal)
  )
  if (input.length === 0 && steps.length === 0) return null
  const text =
    !isRunning && !isWhole
      ? d("guess.notReady")
      : isRunning || isLoading
        ? d("guess.loading")
        : error !== null
          ? d("guess.failed", { reason: inert(error) })
          : value?.length === 0
            ? d("guess.none")
            : d(isInput ? "guess.ofInput" : "guess.of")

  return (
    <section aria-labelledby={GUESSES_ID} className="p-2">
      <h3
        id={GUESSES_ID}
        tabIndex={-1}
        className="text-2xs font-medium text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        {d("guess.title")}
      </h3>
      <p role="status" className="py-1 text-2xs/4 text-muted-foreground">
        {text}
      </p>
      {value && value.length > 0 && (
        <ul className="border">
          {value.map(({ transform, confidence, reason }) => {
            const known = CONFIDENCES.find((name) => name === confidence)
            return (
              <li
                key={transform}
                className="flex items-center gap-2 border-b py-1 pr-1 pl-2 last:border-b-0"
              >
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="flex flex-wrap gap-x-2">
                    <span className="font-medium">{nameOf(transform)}</span>
                    <span className="text-muted-foreground">
                      {d(`guess.${known ?? "low"}`)}
                    </span>
                  </span>
                  <span className="text-2xs/4 text-muted-foreground">
                    {d("guess.reason", { reason: inert(reason, 200) })}
                  </span>
                </span>
                <Button
                  variant="outline"
                  size="icon-sm"
                  aria-label={d("guess.add", { name: nameOf(transform) })}
                  onClick={() => store.addStep(transform)}
                >
                  <PlusIcon />
                </Button>
              </li>
            )
          })}
        </ul>
      )}
    </section>
  )
}

/** Gives every array of bytes a name of its own, so that equal sizes are not taken for equal bytes. */
class NameSource {
  readonly #names = new WeakMap<Uint8Array, string>()
  #count = 0

  of(bytes: Uint8Array): string {
    const known = this.#names.get(bytes)
    if (known !== undefined) return known
    this.#count += 1
    const name = String(this.#count)
    this.#names.set(bytes, name)
    return name
  }
}
