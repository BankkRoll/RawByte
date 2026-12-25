import * as React from "react"
import { TooltipProvider } from "@rawbyte/ui/components/tooltip"

import { ActionContext } from "@/actions/action-context"
import { unavailableReason } from "@/actions/availability"
import { defaultBindings } from "@/actions/bindings"
import { ScreenActions } from "@/actions/screen-actions"
import { ENGINE_STATUS } from "@/engine/status"

import { AI_SAMPLES } from "./agent/ai-samples"
import { COMPONENT_SAMPLES } from "./component-samples"
import { STATE_SAMPLES } from "./state-samples"

const SAMPLES: Readonly<Record<string, () => React.ReactNode>> = {
  ...COMPONENT_SAMPLES,
  ...AI_SAMPLES,
  ...STATE_SAMPLES,
}

const ACTIONS_WITHOUT_EFFECT: React.ContextType<typeof ActionContext> = {
  bindings: defaultBindings("linux"),
  setBindings: () => undefined,
  screenActions: new ScreenActions(),
  run: () => undefined,
  reasonFor: (id) =>
    unavailableReason(id, {
      engine: ENGINE_STATUS,
      tabs: 1,
      panes: 1,
      hasRoomForRailLabels: true,
    }) ?? undefined,
  shortcutFor: () => undefined,
}

function subscribe(onChange: () => void) {
  window.addEventListener("hashchange", onChange)
  return () => window.removeEventListener("hashchange", onChange)
}

/**
 * Shows one sample at `#gallery/<name>`, and links to all of them at `#gallery`.
 *
 * It exists for development and for the browser suite. Everything in it is made up.
 */
export default function Gallery() {
  const hash = React.useSyncExternalStore(subscribe, () => window.location.hash)
  const name = hash.replace(/^#gallery\/?/, "")
  const Sample = Object.hasOwn(SAMPLES, name) ? SAMPLES[name] : undefined

  return (
    <ActionContext value={ACTIONS_WITHOUT_EFFECT}>
      <TooltipProvider delayDuration={0}>
        <main className="flex h-dvh min-w-0 flex-col">
          <h1 className="flex h-11 shrink-0 items-center border-b px-4 text-sm font-medium">
            {name === "" ? "Gallery" : name}
          </h1>
          <div className="min-h-0 flex-1 overflow-y-auto p-6">
            {Sample ? (
              <div
                key={name}
                data-sample={name}
                className="flex max-w-3xl flex-col items-start gap-4"
              >
                <Sample />
              </div>
            ) : (
              <ul className="columns-3xs gap-4 text-xs/5">
                {Object.keys(SAMPLES).map((sample) => (
                  <li key={sample}>
                    <a className="underline" href={`#gallery/${sample}`}>
                      {sample}
                    </a>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </main>
      </TooltipProvider>
    </ActionContext>
  )
}
