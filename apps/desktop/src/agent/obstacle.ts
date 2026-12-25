import { a } from "@/messages/agent"

import { whole } from "./format.ts"
import type { MessageDraft, Obstacle } from "./source.ts"

/** Longest message, in UTF-16 units. Longer content belongs into an attachment. */
const MAX_LENGTH = 100_000

/** Says what is in the way and what helps. */
export function obstacleText(obstacle: Obstacle): {
  what: string
  next: string
} {
  switch (obstacle.kind) {
    case "no_model":
      return { what: a("noModel.title"), next: a("noModel.next") }
    case "offline":
      return {
        what: a("obstacle.offline", { provider: obstacle.provider }),
        next: a("obstacle.offlineNext"),
      }
    case "limit_reached":
      return {
        what: a(`obstacle.limit.${obstacle.limit}`, {
          used: obstacle.used,
          allowed: obstacle.allowed,
        }),
        next: a("obstacle.limitNext"),
      }
    case "mode_off":
      return { what: a("obstacle.modeOff"), next: a("obstacle.modeOffNext") }
  }
}

/** Says that a message is too long, or returns an empty text. */
export function lengthText({ text }: Pick<MessageDraft, "text">): string {
  return text.length > MAX_LENGTH
    ? a("composer.tooLong", { most: whole(MAX_LENGTH) })
    : ""
}

/** Everything that a screen reader hears about a message that cannot be sent. */
export function noticeOf(
  obstacle: Obstacle | null,
  draft: Pick<MessageDraft, "text">
): string {
  const { what = "", next = "" } = obstacle ? obstacleText(obstacle) : {}
  return [what, next, lengthText(draft)].filter(Boolean).join(" ")
}
