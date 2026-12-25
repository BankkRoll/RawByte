import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"

import {
  HOSTILE_APPROVAL,
  LONG_APPROVAL,
  REPLAY_APPROVAL,
  SCOPE_APPROVAL,
} from "../approval/samples"
import type { MemoryChat } from "./memory-chat"
import { QUESTION, WAITING_PLAN } from "./sample-messages"

const OPEN_FOR_MS = 5 * 60_000

const APPROVALS = [
  { label: "Send a request", sample: REPLAY_APPROVAL, place: "open" },
  { label: "Change the scope", sample: SCOPE_APPROVAL, place: "open" },
  { label: "Hostile values", sample: HOSTILE_APPROVAL, place: "open" },
  { label: "Very long change", sample: LONG_APPROVAL, place: "open" },
  { label: "Other conversation", sample: REPLAY_APPROVAL, place: "other" },
  { label: "Outside tool", sample: SCOPE_APPROVAL, place: "none" },
] as const

/** Raises each sample question with a button. It answers nothing itself. */
export function AskBar({ chat }: { chat: MemoryChat }) {
  const count = React.useRef(0)
  return (
    <div
      role="toolbar"
      aria-label="Sample questions"
      className="flex shrink-0 flex-wrap items-center gap-1 border-b bg-muted px-3 py-1 text-xs/5"
    >
      <span className="mr-2">Sample questions, shown in Agent:</span>
      {APPROVALS.map(({ label, sample, place }) => (
        <Button
          key={label}
          variant="outline"
          size="sm"
          onClick={() => {
            count.current += 1
            const { approval, question } = sample
            chat.confirm(
              {
                ...sample,
                approval: {
                  ...approval,
                  id: `${approval.id}_${count.current}`,
                },
                question: { ...question, ends: Date.now() + OPEN_FOR_MS },
              },
              place
            )
          }}
        >
          {label}
        </Button>
      ))}
      <Button
        variant="outline"
        size="sm"
        onClick={() => {
          count.current += 1
          chat.ask({ ...QUESTION, id: `qst_${count.current}` })
        }}
      >
        Question
      </Button>
      <Button
        variant="outline"
        size="sm"
        onClick={() => {
          count.current += 1
          chat.propose({ ...WAITING_PLAN, version: 100 + count.current })
        }}
      >
        Plan
      </Button>
    </div>
  )
}
