import * as React from "react"

/** What a component knows about something that it loads. */
export type Loaded<Value> = {
  /** The latest value for this key, or undefined. */
  value: Value | undefined
  error: string | null
  isLoading: boolean
  retry: () => void
}

type Result<Value> = { key: string; value?: Value; error: string | null }

/** Rejects as soon as the signal is aborted, even when the work does not listen to it. */
async function orAborted<Value>(
  work: Promise<Value>,
  signal: AbortSignal
): Promise<Value> {
  let stop: (() => void) | undefined
  const aborted = new Promise<never>((_, reject) => {
    stop = () => reject(signal.reason as Error)
    signal.addEventListener("abort", stop)
  })
  try {
    return await Promise.race([work, aborted])
  } finally {
    if (stop) signal.removeEventListener("abort", stop)
  }
}

/**
 * Loads something while a component shows it, and stops when it no longer does.
 *
 * @param key Names what to load. A new key starts again. Null loads nothing.
 * @param load Does the work for the current key.
 * @param limit.timeout Longest time in milliseconds, with the message to show after it.
 */
export function useLoaded<Value>(
  key: string | null,
  load: (signal: AbortSignal) => Promise<Value>,
  limit?: { timeout: number; message: string }
): Loaded<Value> {
  const [attempt, setAttempt] = React.useState(0)
  const [result, setResult] = React.useState<Result<Value> | null>(null)
  const current = key === null ? null : `${attempt} ${key}`

  const start = React.useEffectEvent((name: string, stop: AbortController) => {
    const { signal } = stop
    const timer =
      limit === undefined
        ? undefined
        : setTimeout(() => stop.abort(new Error(limit.message)), limit.timeout)
    orAborted(load(signal), signal)
      .then((value) => setResult({ key: name, value, error: null }))
      .catch((error: unknown) => {
        if (signal.aborted && signal.reason === UNMOUNTED) return
        setResult({
          key: name,
          error: error instanceof Error ? error.message : String(error),
        })
      })
      .finally(() => clearTimeout(timer))
  })

  React.useEffect(() => {
    if (current === null) return
    const stop = new AbortController()
    start(current, stop)
    return () => stop.abort(UNMOUNTED)
  }, [current])

  const latest = result?.key === current ? result : null
  return {
    value: latest?.value,
    error: latest?.error ?? null,
    isLoading: current !== null && latest === null,
    retry: () => setAttempt((count) => count + 1),
  }
}

const UNMOUNTED = new Error("The component is gone.")
