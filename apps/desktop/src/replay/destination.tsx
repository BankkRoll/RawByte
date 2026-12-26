/** Says where the request really goes, and what the gate thinks of it. */
import {
  CheckCircleIcon,
  HandPalmIcon,
  type Icon,
  ProhibitIcon,
} from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert, shownHost } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { r } from "@/messages/replay"
import { formatCount } from "@/traffic/formats"
import { Notice } from "@/traffic/inspector/notice"

import { defaultPort } from "./names"
import { readRequest } from "./request"
import type { Decision, Draft } from "./source"
import type { CheckState } from "./tab-work"

const LOOKS: Readonly<
  Record<Decision["verdict"], { icon: Icon; color: string }>
> = {
  allowed: { icon: CheckCircleIcon, color: "text-success" },
  asks: { icon: HandPalmIcon, color: "text-info" },
  blocked: { icon: ProhibitIcon, color: "text-destructive" },
}

/** The hosts that a request names in its three places. */
export type Names = {
  target: string
  /** Null when the message has none, or cannot be read. */
  header: string | null
  /** Null when no name is sent. */
  tls: string | null
  differ: boolean
}

const withoutPort = (host: string, port: number) =>
  host.toLowerCase().replace(new RegExp(`:${port}$`), "")

/** Compares the target with the `Host` field and the name in TLS. */
export function namesOf(draft: Draft): Names {
  const { target, protocol, server_name, message, is_raw } = draft
  const reading = readRequest(message, protocol, !is_raw)
  const wanted = protocol === "http2" ? ":authority" : "host"
  const header =
    "request" in reading
      ? (reading.request.fields.find(
          ({ name }) => name.toLowerCase() === wanted
        )?.value ?? null)
      : null
  const tls =
    server_name.kind === "name"
      ? server_name.name
      : server_name.kind === "none"
        ? null
        : target.host
  const host = target.host.toLowerCase()
  const isDefault = target.port === defaultPort(target.scheme)
  const isSameHeader =
    header === null ||
    (isDefault
      ? withoutPort(header, target.port) === host
      : header.toLowerCase() === `${host}:${target.port}`)
  const isSameTls =
    target.scheme === "http" || tls?.toLowerCase() === target.host.toLowerCase()
  return {
    target: `${target.host}:${target.port}`,
    header,
    tls: target.scheme === "http" ? null : tls,
    differ: !isSameHeader || !isSameTls,
  }
}

/** Shows the three names side by side when they are not the same. */
export function NameDifference({ draft }: { draft: Draft }) {
  const names = namesOf(draft)
  if (!names.differ) return null
  const rows = [
    [r("names.connects"), names.target],
    [r("names.host"), names.header],
    ...(draft.target.scheme === "https" ? [[r("names.tls"), names.tls]] : []),
  ] as const
  return (
    <div
      role="note"
      data-testid="name-difference"
      className="shrink-0 border-b bg-card px-2 py-1 text-2xs/4"
    >
      <p className="font-medium text-warning">{r("names.differ")}</p>
      <dl className="flex flex-wrap gap-x-4">
        {rows.map(([label, value]) => (
          <div key={label} className="flex min-w-0 gap-1">
            <dt className="shrink-0 text-muted-foreground">{label}</dt>
            <dd className="min-w-0 wrap-anywhere">
              {value === null ? (
                r("names.none")
              ) : (
                <UntrustedText text={shownHost(value).text} limit={300} />
              )}
            </dd>
          </div>
        ))}
      </dl>
    </div>
  )
}

/** Shows what the gate says about the destination and every other host in the message. */
export function GateLine({
  check,
  onAgain,
}: {
  check: CheckState
  onAgain: () => void
}) {
  const { value, error } = check
  if (error !== null) {
    return (
      <div
        role="alert"
        className="flex shrink-0 items-center gap-2 border-b bg-card px-2 py-1 text-2xs/4"
      >
        <span className="min-w-0 flex-1 wrap-anywhere text-destructive">
          {r("gate.failed", { reason: inert(error) })}
        </span>
        <Button variant="outline" size="xs" onClick={onAgain}>
          {r("gate.again")}
        </Button>
      </div>
    )
  }
  if (!value) {
    return (
      <p
        aria-busy="true"
        className="flex h-7 shrink-0 items-center gap-2 border-b px-2 text-2xs text-muted-foreground"
      >
        <Spinner aria-hidden="true" className="size-3" />
        {r("gate.checking")}
      </p>
    )
  }
  const { decision } = value
  const { icon: VerdictIcon, color } = LOOKS[decision.verdict]
  const refused = decision.hosts.filter(({ is_allowed }) => !is_allowed)
  return (
    <section
      aria-label={r("gate.label")}
      data-verdict={decision.verdict}
      className="shrink-0"
    >
      <div className="flex min-h-7 flex-wrap items-center gap-x-2 border-b px-2 py-1 text-2xs/4">
        <VerdictIcon
          aria-hidden="true"
          className={cn("size-3 shrink-0", color)}
        />
        <span className={cn("min-w-0 wrap-anywhere", color)}>
          {r(`gate.${decision.verdict}`, {
            destination: inert(decision.destination, 300),
          })}
        </span>
        {decision.address !== null && (
          <span className="text-muted-foreground">
            {r("gate.address", { address: inert(decision.address, 60) })}
          </span>
        )}
        <span className="min-w-0 wrap-anywhere text-muted-foreground">
          <UntrustedText text={decision.reason} limit={300} />
        </span>
      </div>
      {refused.map(({ place, name, reason }, index) => (
        <Notice key={index} isWarning>
          {r("gate.hostBlocked", {
            place: inert(place, 60),
            name: inert(shownHost(name).text, 200),
            reason: inert(reason, 300),
          })}
        </Notice>
      ))}
      {decision.requests > 1 && (
        <Notice isWarning>
          {r("gate.requests", { count: formatCount(decision.requests) })}
        </Notice>
      )}
      {decision.has_reduced_checks && (
        <Notice isWarning>{r("gate.reduced")}</Notice>
      )}
    </section>
  )
}
