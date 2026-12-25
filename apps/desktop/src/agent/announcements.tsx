/** What a screen reader hears from the agent, once, however many screens show it. */
import * as React from "react"

/** The lines that a screen reports. An empty one is silent. */
export type Report = {
  /** How the newest answer stands. */
  answer: string
  /** Why no message can be sent. */
  notice: string
  /** What waits for the person. It interrupts. */
  waiting: string
}

const SILENCE: Report = { answer: "", notice: "", waiting: "" }

/** Collects the reports of all agent screens. */
export class Announcer {
  readonly #reports = new Map<string, Report>()
  readonly #listeners = new Set<() => void>()
  #shown: Report & { said: string } = { ...SILENCE, said: "" }

  /** Reads what is announced now. */
  readonly get = () => this.#shown

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }

  /** Replaces what a screen reports. Null when the screen is gone. */
  report(screen: string, report: Report | null): void {
    if (report === null) this.#reports.delete(screen)
    else this.#reports.set(screen, report)
    // All screens show the same conversation, so the first one speaks for the others.
    const [first = SILENCE] = this.#reports.values()
    this.#show({ ...first, said: this.#shown.said })
  }

  /** Says the result of something that the person just did. */
  say(said: string): void {
    this.#show({ ...this.#shown, said })
  }

  #show(next: Report & { said: string }): void {
    const old = this.#shown
    if (
      old.answer === next.answer &&
      old.notice === next.notice &&
      old.waiting === next.waiting &&
      old.said === next.said
    ) {
      return
    }
    this.#shown = next
    for (const listener of this.#listeners) listener()
  }
}

/**
 * The only live regions of the agent. They stay in the page while screens come and go, because a
 * region that appears together with its text is often not read out.
 */
export function Announcements({ announcer }: { announcer: Announcer }) {
  const { answer, notice, waiting, said } = React.useSyncExternalStore(
    announcer.subscribe,
    announcer.get
  )
  return (
    <div data-slot="agent-announcements" className="sr-only">
      <p role="status" aria-live="polite">
        {answer}
      </p>
      <p role="status" aria-live="polite">
        {notice}
      </p>
      <p role="status" aria-live="polite">
        {said}
      </p>
      <p role="alert" aria-live="assertive">
        {waiting}
      </p>
    </div>
  )
}
