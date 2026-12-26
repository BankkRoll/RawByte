/** Hands requests, messages and selected bytes to the agent. Nothing is sent by it. */
import * as React from "react"
import { toast } from "sonner"

import type { ScreenActionMap } from "@/actions/screen-actions"
import { useAgent } from "@/agent/agent-context"
import type { Attachment, ExchangePart } from "@/agent/source"
import { t } from "@/messages"
import { c } from "@/messages/capture"

import { urlOf } from "./copy/table"
import { formatCount } from "./formats"
import type { SelectedPlace } from "./message-selection"
import type { MessageSide, SideInput, TrafficRow } from "./source"
import type { Traffic } from "./traffic-context"

/** Most requests that go along at once. More would fill the context of almost every model. */
export const MOST_ASKED = 20

const nameOf = (row: TrafficRow) =>
  `${row.traffic.untrusted_content.method} ${urlOf(row)}`

/** Describes a request, or one part of it, for the agent. The part comes first in its name. */
export function attachmentOf(row: TrafficRow, part?: ExchangePart): Attachment {
  const name = nameOf(row)
  const label = !part
    ? name
    : part.range === null
      ? t(`askAgent.${part.side}`, { name })
      : t(`askAgent.${part.side}Bytes`, {
          count: formatCount(part.range.length),
          name,
        })
  return {
    kind: "exchange",
    id: row.id,
    label: { untrusted_content: label },
    tokens: null,
    ...(part && { part }),
  }
}

/**
 * Offers the actions that hand something to the agent.
 *
 * @param rows The selected requests.
 * @param active The request in the inspector.
 */
export function useAskAgent(
  { selectedBytes }: Traffic,
  rows: readonly TrafficRow[],
  active: TrafficRow | null
): ScreenActionMap {
  const agent = useAgent()
  const place = React.useSyncExternalStore(
    selectedBytes.subscribe,
    selectedBytes.place
  )
  const noAgent = agent ? undefined : t("unavailable.noAgent")
  const ask = (attachments: readonly Attachment[]) => {
    agent?.askAbout(attachments).catch((error: unknown) =>
      toast.error(t("askAgent.failed"), {
        description: error instanceof Error ? error.message : undefined,
      })
    )
  }
  const askPart = (part: ExchangePart) => () => {
    if (active) ask([attachmentOf(active, part)])
  }
  const noActive = active ? undefined : t("unavailable.noSelection")
  const isHere = place !== null && place.id === active?.id
  return {
    "traffic.askAgent": {
      run: () => ask(rows.map((row) => attachmentOf(row))),
      reason:
        noAgent ??
        (rows.length === 0
          ? t("unavailable.noSelection")
          : rows.length > MOST_ASKED
            ? t("askAgent.tooMany", { most: MOST_ASKED })
            : undefined),
    },
    "message.askRequest": {
      run: askPart({ side: "request", range: null }),
      reason: noAgent ?? noActive,
    },
    "message.askResponse": {
      run: askPart({ side: "response", range: null }),
      reason:
        noAgent ??
        noActive ??
        (active?.status === null ? t("inspector.noResponse") : undefined),
    },
    "message.askSelection": {
      run: () => {
        if (!isHere || !place.range) return
        const { side, range } = place
        if (isOriginal(side)) askPart({ side, range })()
      },
      reason: noAgent ?? selectionReason(isHere ? place : null),
    },
  }
}

/** The agent reads messages as their authors wrote them, and places count in those bytes. */
const isOriginal = (side: SideInput): side is MessageSide =>
  side === "request" || side === "response"

const selectionReason = (place: SelectedPlace | null) =>
  !place
    ? t("unavailable.noBytes")
    : place.range === null
      ? t("askAgent.notExact")
      : isOriginal(place.side)
        ? undefined
        : c("version.notForAgent")
