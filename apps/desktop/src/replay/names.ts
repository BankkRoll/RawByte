/** Names and short texts of requests and versions. Values of a target become one safe line. */
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { r } from "@/messages/replay"
import { formatSize } from "@/traffic/formats"

import type { Change, Protocol, Sent, Tab, Target, Version } from "./source"

/** The name of a request in the list, for labels. */
export function tabName(tab: Tab): string {
  if (tab.name !== null) return inert(tab.name, 100)
  const start = `${tab.method} ${tab.path}`.trim()
  return start === "" ? r("list.unnamed") : inert(start, 100)
}

/** The port that a scheme uses when none is written. */
export const defaultPort = (scheme: Target["scheme"]): number =>
  scheme === "https" ? 443 : 80

/** Writes a protocol the way people know it. */
export const protocolName = (protocol: Protocol): string => r(`bar.${protocol}`)

const changeName = ({ part, name }: Change) =>
  r(`change.${part}`, { name: inert(name ?? "", 40) })

/** Says in a few words what a version changed. */
export function changeText({ changes }: Version): string {
  const [first, ...more] = changes
  if (!first) return r("change.none")
  return more.length === 0
    ? changeName(first)
    : r("change.more", { first: changeName(first), count: more.length })
}

/** The hop that holds the answer: the last one that was sent. */
export function answerOf({ hops }: Version) {
  return hops.findLast(({ exchange }) => exchange !== null) ?? null
}

/** Whether the last redirect led out of the scope. */
export const isBlockedAtEnd = ({ hops }: Version): boolean =>
  (hops.at(-1)?.blocked ?? null) !== null

/** Says how a version ended, for lists. */
export function resultText(version: Version): string {
  if (version.outcome === "failed") return r("versions.failedShort")
  if (version.outcome === "cancelled") return r("versions.cancelledShort")
  if (isBlockedAtEnd(version)) return r("versions.blockedShort")
  const status = answerOf(version)?.status ?? null
  return status === null ? r("versions.noStatus") : String(status)
}

/** Says how much of a request left. */
export function sentText({ at_least, at_most, total }: Sent): string {
  const values = {
    least: formatSize(at_least),
    most: formatSize(at_most),
    sent: formatSize(at_least),
    total: formatSize(total),
  }
  if (at_most === 0) return r("sent.nothing")
  if (at_least !== at_most) return r("sent.between", values)
  return r(at_least >= total ? "sent.all" : "sent.part", values)
}
