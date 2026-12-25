import { Confirmation } from "@rawbyte/ui/components/ai/confirmation"

import { q } from "@/messages/approval"

/**
 * Asks whether to quit while work is running. It stands in the window itself and has the focus,
 * because the person has just closed the app.
 */
export function QuitQuestion({
  running,
  onAnswer,
}: {
  /** Number of tasks that would stop. */
  running: number
  onAnswer: (isYes: boolean) => void
}) {
  return (
    <div
      data-slot="quit-question"
      className="flex min-h-0 w-full flex-col"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.repeat) return
        event.stopPropagation()
        onAnswer(false)
      }}
    >
      <Confirmation
        heading={q("quit.heading")}
        sentence={q("quit.title")}
        isHighRisk={false}
        subject={String(running)}
        moreBelow={q("moreBelow")}
        isBusy={false}
        facts={
          <p>
            {running === 1 ? q("quit.one") : q("quit.many", { count: running })}
          </p>
        }
        actions={[
          {
            id: "stay",
            label: q("quit.stay"),
            variant: "outline",
            hasFocus: true,
            onPress: () => onAnswer(false),
          },
          {
            id: "quit",
            label: q("quit.quit"),
            variant: "default",
            needsEnd: true,
            onPress: () => onAnswer(true),
          },
        ]}
      />
    </div>
  )
}
