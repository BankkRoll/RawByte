import * as React from "react"
import { toast } from "sonner"

import { useScreenActions } from "@/actions/action-context"
import { t } from "@/messages"
import { f } from "@/messages/capture-frame"

import {
  reportFailure,
  useCapture,
  useCaptureSource,
  useCaptureView,
} from "./capture-context"
import type { CaptureStore, CaptureView } from "./store"

const Stopped = React.lazy(async () => ({
  default: (await import("./capture-strips")).Stopped,
}))
const Closing = React.lazy(async () => ({
  default: (await import("./capture-strips")).Closing,
}))

/** Starts the proxy and says what the person has to know. */
export async function startProxy(
  store: CaptureStore,
  port: number | null
): Promise<void> {
  try {
    const warnings = await store.startProxy(port)
    if (warnings.length > 0) {
      toast.warning(f("started.title"), {
        id: "started",
        description: warnings.join(" "),
      })
    }
  } catch (error) {
    reportFailure("failed.start", error)
  }
}

/** Stops the proxy, or says why that failed. */
export const stopProxy = (store: CaptureStore): Promise<void> =>
  store
    .stopProxy()
    .catch((error: unknown) => reportFailure("failed.stop", error))

/** Why the proxy cannot start now, or undefined. */
export function whyNotStart(view: CaptureView): string | undefined {
  if (view.work) return f(`off.${view.work}`)
  if (view.proxy) return f("off.running")
  return view.isStopped ? f("off.stopped") : undefined
}

/**
 * Carries out the actions of the proxy on every screen, and shows below the top bar what concerns
 * all traffic: that it is stopped, and what happens to items that are no longer held.
 */
export function CaptureBar() {
  const source = useCaptureSource()
  const store = useCapture()
  const view = useCaptureView(store)
  const [closed, setClosed] = React.useState(0)
  const unknown = {
    run: () => undefined,
    reason: f(source ? "off.reading" : "off.noProject"),
  }

  useScreenActions({
    ...(store && view
      ? {
          "proxy.start": {
            run: () => void startProxy(store, null),
            reason: whyNotStart(view),
          },
          "proxy.stop": {
            run: () => void stopProxy(store),
            reason: view.work
              ? f(`off.${view.work}`)
              : view.proxy
                ? undefined
                : f("off.notRunning"),
          },
          "intercept.toggle": {
            run: () =>
              void store
                .toggle()
                .catch((error: unknown) => reportFailure("failed.hold", error)),
            reason: view.proxy ? undefined : f("off.notRunning"),
          },
        }
      : {
          "proxy.start": unknown,
          "proxy.stop": unknown,
          "intercept.toggle": unknown,
        }),
    // SECURITY: it needs nothing that is known here, because it has to work when nothing is.
    "scope.stopAll": source
      ? {
          run: () =>
            void source
              .stopAll()
              .then(
                (done) => setClosed(done.closed),
                (error: unknown) => reportFailure("failed.stopAll", error)
              )
              .finally(() => void store?.refresh()),
        }
      : unknown,
  })

  if (!store || !view) return null
  return (
    <React.Suspense>
      {view.isStopped && <Stopped store={store} closed={closed} />}
      {view.asksAbout && (
        <Closing store={store} view={view} next={view.asksAbout} />
      )}
    </React.Suspense>
  )
}

/** Names the state of the proxy for the top bar. */
export function proxyWords(view: CaptureView | null): {
  text: string
  label: string
  isOn: boolean
} {
  if (view?.proxy) {
    const { address } = view.proxy
    const port = address.slice(address.lastIndexOf(":") + 1)
    return {
      text: f("top.on", { port }),
      label: f("top.onLabel", { port, address }),
      isOn: true,
    }
  }
  const text = view?.isStopped ? f("top.stopped") : t("topBar.proxyOff")
  return { text, label: text, isOn: false }
}
