import type * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { type MessageKey, t } from "@/messages"
import { c, isCaptureText } from "@/messages/capture"
import { ErrorState, LoadingState } from "@/states/screen-states"

import { Status } from "../cells"
import { formatDuration, formatMoment } from "../formats"
import type {
  ExchangeDetails,
  ExchangeId,
  ExchangeTimings,
  TlsDetails,
  TrafficRow,
  TrafficSource,
} from "../source"
import { useLoaded } from "../use-loaded"

/** One step of an exchange, in milliseconds from its start. */
export type Phase = {
  name: MessageKey
  start: number
  end: number
}

/** Turns moments into steps. A step whose moment is unknown is left out. */
export function phasesOf(timings: ExchangeTimings): Phase[] {
  const moments = [
    ["details.connect", timings.connected],
    ["details.secure", timings.secured],
    ["details.send", timings.last_sent],
    ["details.wait", timings.first_received],
    ["details.receive", timings.finished],
  ] as const
  const phases: Phase[] = []
  let start = 0
  for (const [name, end] of moments) {
    if (end === null) continue
    // Clocks that disagree must not give a bar a negative width.
    phases.push({ name, start, end: Math.max(start, end) })
    start = Math.max(start, end)
  }
  return phases
}

/** Timing, connection, TLS, redirects and origin of one exchange. */
export function DetailsView({
  source,
  row,
  onOpen,
}: {
  source: TrafficSource
  row: TrafficRow
  onOpen: (id: ExchangeId) => void
}) {
  const { value, error, retry } = useLoaded(
    `${row.id} ${row.status ?? ""}`,
    (signal) => source.details(row.id, signal)
  )
  if (error !== null) {
    return (
      <ErrorState
        title={t("details.failedTitle")}
        reason={error}
        code="traffic.details"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={t("inspector.exchange")} />
  const { context } = row
  const { initiator } = value
  return (
    <div
      role="region"
      aria-label={t("inspector.details")}
      tabIndex={0}
      className="@container/details size-full overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
    >
      <div className="grid gap-4 p-3 @min-[640px]/details:grid-cols-2">
        <Group title={t("details.timing")}>
          <Timing timings={value.timings} />
        </Group>
        <Group title={t("details.connection")}>
          <Facts
            facts={[
              ["details.protocol", value.protocol],
              ["details.address", value.ip],
              ["details.port", row.port === null ? null : String(row.port)],
              [
                "details.scope",
                context.in_scope === null
                  ? null
                  : t(
                      context.in_scope
                        ? "details.inScope"
                        : "traffic.outOfScope"
                    ),
              ],
            ]}
          />
          <Ending details={value} />
        </Group>
        <Group title={t("details.tls")}>
          {value.tls ? (
            <Tls tls={value.tls} />
          ) : (
            <p className="text-muted-foreground">
              {t(
                value.is_encrypted === false
                  ? "details.noTls"
                  : "details.unknown"
              )}
            </p>
          )}
        </Group>
        <Group title={t("details.initiator")}>
          <Facts
            facts={[
              ["details.source", context.source],
              ["details.identity", context.identity],
              ["details.process", initiator.process],
              ["details.device", initiator.device],
              ["details.referrer", initiator.referrer],
            ]}
          />
        </Group>
        <Group title={t("details.redirects")}>
          <Redirects steps={value.redirects} current={row.id} onOpen={onOpen} />
        </Group>
      </div>
    </div>
  )
}

/** How the exchange ended. Lines that would say nothing are left out. */
function Ending({ details }: { details: ExchangeDetails }) {
  const { outcome, failure, interim, trailers, outside } = details
  const name = `outcome.${outcome}`
  const facts = [
    ["details.outcome", isCaptureText(name) ? c(name) : outcome],
    ["details.failure", failure],
    ["details.outside", outside],
    ["details.interim", interim.length > 0 ? interim.join(", ") : null],
    [
      "details.trailers",
      trailers.length > 0
        ? trailers.map((field) => `${field.name}: ${field.value}`).join("; ")
        : null,
    ],
  ] as const
  return (
    <dl className="grid grid-cols-[minmax(7rem,auto)_minmax(0,1fr)] gap-x-3">
      {facts.map(
        ([label, value]) =>
          value !== null && (
            <div key={label} className="col-span-2 grid grid-cols-subgrid">
              <dt className="text-muted-foreground">{c(label)}</dt>
              <dd className="wrap-anywhere">
                <UntrustedText text={value} limit={2_000} />
              </dd>
            </div>
          )
      )}
    </dl>
  )
}

function Group({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <section className="flex min-w-0 flex-col gap-1 text-xs/5">
      <h3 className="border-b pb-1 text-2xs font-medium text-muted-foreground">
        {title}
      </h3>
      {children}
    </section>
  )
}

function Facts({
  facts,
}: {
  facts: readonly (readonly [MessageKey, string | null])[]
}) {
  return (
    <dl className="grid grid-cols-[minmax(7rem,auto)_minmax(0,1fr)] gap-x-3">
      {facts.map(([name, value]) => (
        <div key={name} className="col-span-2 grid grid-cols-subgrid">
          <dt className="text-muted-foreground">{t(name)}</dt>
          <dd className="wrap-anywhere">
            {value === null ? (
              <span className="text-muted-foreground">
                {t("details.unknown")}
              </span>
            ) : (
              <UntrustedText text={value} limit={2_000} />
            )}
          </dd>
        </div>
      ))}
    </dl>
  )
}

function Timing({ timings }: { timings: ExchangeTimings | null }) {
  const phases = timings === null ? [] : phasesOf(timings)
  const total = phases.at(-1)?.end ?? 0
  if (timings === null || phases.length === 0) {
    return <p className="text-muted-foreground">{t("details.unknown")}</p>
  }
  const percent = (value: number) =>
    `${total === 0 ? 0 : (value / total) * 100}%`
  return (
    <>
      {timings.reused === true && <p>{t("details.reused")}</p>}
      <dl className="grid grid-cols-[auto_minmax(3rem,1fr)_auto] items-center gap-x-3">
        {phases.map(({ name, start, end }) => (
          <div key={name} className="col-span-3 grid grid-cols-subgrid">
            <dt className="text-muted-foreground">{t(name)}</dt>
            <dd aria-hidden="true" className="relative my-auto h-2 bg-muted">
              <span
                className="absolute inset-y-0 min-w-px bg-info"
                style={{ left: percent(start), width: percent(end - start) }}
              />
            </dd>
            <dd className="text-right tabular-nums">
              {formatDuration(end - start)}
            </dd>
          </div>
        ))}
        <div className="col-span-3 grid grid-cols-subgrid border-t">
          <dt className="col-span-2 text-muted-foreground">
            {t("details.total")}
          </dt>
          <dd className="text-right tabular-nums">{formatDuration(total)}</dd>
        </div>
      </dl>
    </>
  )
}

function Tls({ tls }: { tls: TlsDetails }) {
  return (
    <>
      <Facts
        facts={[
          ["details.version", tls.version],
          ["details.cipher", tls.cipher],
          ["details.keyExchange", tls.key_exchange],
          ["details.agreed", tls.protocol],
          [
            "details.serverName",
            tls.sent_name === null
              ? null
              : t(tls.sent_name ? "details.yes" : "details.no"),
          ],
          ["details.subject", tls.subject],
          ["details.issuer", tls.issuer],
          [
            "details.validUntil",
            tls.valid_until === null ? null : formatMoment(tls.valid_until),
          ],
        ]}
      />
      {tls.problems === null && (
        <p className="text-muted-foreground">
          {t("details.certificateUnknown")}
        </p>
      )}
      {tls.problems?.length === 0 && <p>{t("details.certificateValid")}</p>}
      {tls.problems !== null && tls.problems.length > 0 && (
        <ul className="text-warning">
          {tls.problems.map((problem, index) => (
            <li key={index} className="flex gap-1.5">
              <WarningIcon aria-hidden className="mt-1 size-3 shrink-0" />
              <span className="min-w-0 wrap-anywhere">
                <UntrustedText text={problem} limit={500} />
              </span>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}

function Redirects({
  steps,
  current,
  onOpen,
}: {
  steps: ExchangeDetails["redirects"]
  current: ExchangeId
  onOpen: (id: ExchangeId) => void
}) {
  if (steps.length === 0) return <p>{t("details.noRedirects")}</p>
  return (
    <ol className="flex flex-col gap-1">
      {steps.map(({ id, status, url }, index) => (
        <li key={index} className="flex items-start gap-2">
          <span className="w-8 shrink-0">
            {status !== null && <Status status={status} />}
          </span>
          <span className="min-w-0 flex-1 wrap-anywhere">
            <UntrustedText text={url} limit={500} />
          </span>
          {id === current ? (
            <span className="shrink-0 text-muted-foreground">
              {t("details.current")}
            </span>
          ) : (
            id !== null && (
              <Button variant="outline" size="xs" onClick={() => onOpen(id)}>
                {t("details.open")}
              </Button>
            )
          )}
        </li>
      ))}
    </ol>
  )
}
