import * as React from "react"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"
import { toast } from "sonner"

import { r } from "@/messages/replay"

import { defaultPort, protocolName } from "./names"
import { convertRequest } from "./request"
import type {
  Draft,
  IdentityChoice,
  Protocol,
  ReplayLimits,
  ServerName,
} from "./source"
import type { EditName } from "./tab-work"

const REDIRECTS = [1, 3, 5, 10, 20]
const NONE = "none"

/** Whether text can be a host: a name or an address, without anything around it. */
export const isHost = (text: string): boolean =>
  /^(?:\[[\da-f:.]+\]|[^\s/\\?#@:[\]]+)$/i.test(text)

/** Reads a port, or returns null. */
export function readPort(text: string): number | null {
  if (!/^\d{1,5}$/.test(text)) return null
  const port = Number(text)
  return port >= 1 && port <= 65_535 ? port : null
}

type Change = (change: Partial<Draft>, name?: EditName) => void

type Choice = { value: string; label: string }

function Choose({
  label,
  value,
  choices,
  isReadOnly,
  onChange,
  className,
}: {
  label: string
  value: string
  choices: readonly Choice[]
  isReadOnly: boolean
  onChange: (value: string) => void
  className?: string
}) {
  const id = React.useId()
  return (
    <div className={cn("flex min-w-0 flex-col gap-1", className)}>
      <Label htmlFor={id} className="text-2xs text-muted-foreground">
        {label}
      </Label>
      <Select value={value} disabled={isReadOnly} onValueChange={onChange}>
        <SelectTrigger id={id} className="w-full min-w-0">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {choices.map((choice) => (
            <SelectItem key={choice.value} value={choice.value}>
              {choice.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  )
}

/**
 * A text field for a value that is not always valid while it is typed. Only valid text gets out.
 */
function CheckedField({
  label,
  value,
  problem,
  isReadOnly,
  read,
  className,
}: {
  label: string
  value: string
  /** What to do about text that is not valid. */
  problem: string
  isReadOnly: boolean
  /** Takes valid text over, or returns false. */
  read: (text: string) => boolean
  className?: string
}) {
  const id = React.useId()
  const [typed, setTyped] = React.useState<{
    from: string
    text: string
  } | null>(null)
  // Text that was refused stays only as long as the value under it is the same.
  const isKept = typed?.from === value
  const text = isKept ? typed.text : value
  return (
    <div className={cn("flex min-w-0 flex-col gap-1", className)}>
      <Label htmlFor={id} className="text-2xs text-muted-foreground">
        {label}
      </Label>
      <Input
        id={id}
        value={text}
        readOnly={isReadOnly}
        aria-invalid={isKept || undefined}
        aria-describedby={isKept ? `${id}-problem` : undefined}
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
        onChange={({ target }) =>
          setTyped(
            read(target.value) ? null : { from: value, text: target.value }
          )
        }
      />
      {isKept && (
        <p
          id={`${id}-problem`}
          role="alert"
          className="text-2xs text-destructive"
        >
          {problem}
        </p>
      )}
    </div>
  )
}

/** Protocol, target, identity, redirects, connection and TLS name. */
export function RequestBar({
  draft,
  limits,
  identities,
  isReadOnly,
  onChange,
}: {
  draft: Draft
  limits: ReplayLimits
  identities: readonly IdentityChoice[]
  isReadOnly: boolean
  onChange: Change
}) {
  const { protocol, target, identity, redirects, server_name } = draft
  const shared = { isReadOnly }

  const changeProtocol = (next: Protocol) => {
    if (next === protocol) return
    const converted = convertRequest(draft.message, next, !draft.is_raw, target)
    if ("problem" in converted) {
      toast.error(
        r(
          converted.problem === "chunked"
            ? "bar.convertChunked"
            : "bar.convertUnreadable"
        )
      )
      return
    }
    onChange({ protocol: next, message: converted.bytes })
    toast(r("bar.converted", { protocol: protocolName(next) }))
  }
  const most = redirects.follow ? redirects.most : 0
  const counts = [
    ...new Set([
      ...REDIRECTS.filter((count) => count <= limits.redirects),
      most,
    ]),
  ]
    .filter((count) => count > 0)
    .sort((a, b) => a - b)
  const known = identities.some(({ id }) => id === identity)

  return (
    <div
      role="group"
      aria-label={r("bar.label")}
      className="flex shrink-0 flex-wrap items-start gap-2 border-b p-2"
    >
      <Choose
        {...shared}
        label={r("bar.protocol")}
        value={protocol}
        className="w-26"
        choices={[...new Set([...limits.protocols, protocol])].map((value) => ({
          value,
          label: protocolName(value),
        }))}
        onChange={(value) =>
          changeProtocol(value === "http2" ? "http2" : "http1")
        }
      />
      <Choose
        {...shared}
        label={r("bar.scheme")}
        value={target.scheme}
        className="w-20"
        choices={["https", "http"].map((value) => ({ value, label: value }))}
        onChange={(value) => {
          const scheme = value === "http" ? "http" : "https"
          const isDefault = target.port === defaultPort(target.scheme)
          const port = isDefault ? defaultPort(scheme) : target.port
          onChange({ target: { ...target, scheme, port } })
        }}
      />
      <CheckedField
        {...shared}
        label={r("bar.host")}
        value={target.host}
        problem={r("bar.badHost")}
        className="min-w-40 flex-1"
        read={(host) => {
          if (!isHost(host)) return false
          onChange({ target: { ...target, host } }, "host")
          return true
        }}
      />
      <CheckedField
        {...shared}
        label={r("bar.port")}
        value={String(target.port)}
        problem={r("bar.badPort")}
        className="w-24"
        read={(text) => {
          const port = readPort(text)
          if (port === null) return false
          onChange({ target: { ...target, port } }, "port")
          return true
        }}
      />
      <Choose
        {...shared}
        label={r("bar.identity")}
        value={identity === null ? NONE : `=${identity}`}
        className="min-w-32 flex-1"
        choices={[
          { value: NONE, label: r("bar.noIdentity") },
          ...identities.map(({ id, name, state }) => ({
            value: `=${id}`,
            label:
              state === "expired"
                ? r("bar.expired", { name: inert(name, 60) })
                : inert(name, 60),
          })),
          // The one that was chosen may be gone, and that must stay visible.
          ...(identity !== null && !known
            ? [{ value: `=${identity}`, label: inert(identity, 60) }]
            : []),
        ]}
        onChange={(value) =>
          onChange({ identity: value === NONE ? null : value.slice(1) })
        }
      />
      <Choose
        {...shared}
        label={r("bar.redirects")}
        value={String(most)}
        className="w-36"
        choices={[
          { value: "0", label: r("bar.redirectsNone") },
          ...counts.map((count) => ({
            value: String(count),
            label: r("bar.redirectsMost", { count }),
          })),
        ]}
        onChange={(value) => {
          const count = Number(value)
          onChange({
            redirects: {
              follow: count > 0,
              most: count > 0 ? count : redirects.most,
            },
          })
        }}
      />
      <Choose
        {...shared}
        label={r("bar.connection")}
        value={draft.reuses_connection ? "reuse" : "new"}
        className="w-36"
        choices={[
          { value: "reuse", label: r("bar.connectionReuse") },
          { value: "new", label: r("bar.connectionNew") },
        ]}
        onChange={(value) => onChange({ reuses_connection: value === "reuse" })}
      />
      {target.scheme === "https" && (
        <ServerNameField
          {...shared}
          value={server_name}
          host={target.host}
          onChange={(next, name) => onChange({ server_name: next }, name)}
        />
      )}
    </div>
  )
}

function ServerNameField({
  value,
  host,
  isReadOnly,
  onChange,
}: {
  value: ServerName
  host: string
  isReadOnly: boolean
  onChange: (value: ServerName, name?: EditName) => void
}) {
  return (
    <>
      <Choose
        label={r("bar.serverName")}
        value={value.kind}
        isReadOnly={isReadOnly}
        className="w-36"
        choices={[
          { value: "target", label: r("bar.serverNameTarget") },
          { value: "none", label: r("bar.serverNameNone") },
          { value: "name", label: r("bar.serverNameOther") },
        ]}
        onChange={(kind) =>
          onChange(
            kind === "name"
              ? { kind, name: host }
              : { kind: kind === "none" ? "none" : "target" }
          )
        }
      />
      {value.kind === "name" && (
        <CheckedField
          label={r("bar.serverNameValue")}
          value={value.name}
          problem={r("bar.badHost")}
          isReadOnly={isReadOnly}
          className="min-w-40 flex-1"
          read={(name) => {
            if (!isHost(name)) return false
            onChange({ kind: "name", name }, "serverName")
            return true
          }}
        />
      )}
    </>
  )
}
