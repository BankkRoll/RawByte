import * as React from "react"

import { engine } from "./client"
import { answerQuit } from "./leaving"

const QuitQuestion = React.lazy(async () => ({
  default: (await import("@/approval/quit-question")).QuitQuestion,
}))

/** Asks whether to quit when the person has closed the app while work is running. */
export function LeavingQuestion() {
  const [running, setRunning] = React.useState<number | null>(null)
  const place = React.useRef<Element | null>(null)

  React.useEffect(() => {
    if (!engine) return
    let isCurrent = true
    const stop = engine.watch((notice) => {
      if (!isCurrent || !("leaving" in notice)) return
      place.current = document.activeElement
      setRunning(notice.leaving.running)
    })
    // The status in the bottom bar tells when the shell cannot be heard.
    stop.catch(() => undefined)
    return () => {
      isCurrent = false
      stop.then(
        (end) => end(),
        () => undefined
      )
    }
  }, [])

  if (running === null) return null
  return (
    <div className="flex max-h-1/2 shrink-0 border-b p-2">
      <React.Suspense>
        <QuitQuestion
          running={running}
          onAnswer={(isYes) => {
            answerQuit(isYes).then(
              () => {
                setRunning(null)
                // The pressed button is gone, and the focus must not go with it.
                if (place.current instanceof HTMLElement) place.current.focus()
              },
              // The question stays, so that it can be answered again.
              () => undefined
            )
          }}
        />
      </React.Suspense>
    </div>
  )
}
