import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { useAgent } from "@/agent/agent-context"
import { reasonOf } from "@/agent/chat-context"
import { fullTime, moment } from "@/agent/format"
import { type Loaded, useLoaded } from "@/agent/use-loaded"
import { useNow } from "@/agent/use-now"
import { a } from "@/messages/agent"
import { p, type PermissionTextKey } from "@/messages/permissions"
import { useProjects } from "@/projects/projects-context"
import { SettingRow } from "@/settings/setting-row"
import { MODES, NEW_STATE, type WelcomeState } from "@/welcome/state"
import { webviewStore } from "@/welcome/store"

import { PermissionsContext } from "./permissions-context"
import { RuleList } from "./rule-list"
import type { PermissionsSource } from "./source"

/** What may happen without a question, what always asks, and how to take a permission away. */
export function PermissionSettings() {
  const source = React.use(PermissionsContext)
  const projects = useProjects()?.state
  const hasNoProject = projects?.phase === "ready" && projects.open === null
  return (
    <>
      <StandardMode />
      <AlwaysAsks />
      {source ? (
        <EnginePermissions source={source} />
      ) : (
        <Group
          title={p(hasNoProject ? "needsProject.title" : "needsEngine.title")}
        >
          <p className="text-muted-foreground">
            {p(hasNoProject ? "needsProject.text" : "needsEngine.text")}
          </p>
        </Group>
      )}
    </>
  )
}

const STANDARD = NEW_STATE.answers.mode

function StandardMode() {
  const [mode, setMode] = React.useState(() => webviewStore.load().answers.mode)
  const [hasFailed, setHasFailed] = React.useState(false)
  // Only a new conversation reads it, and nothing provides conversations yet.
  const isUsed = useAgent() !== null
  const save = async (next: WelcomeState["answers"]["mode"]) => {
    try {
      const state = webviewStore.load()
      await webviewStore.save({
        ...state,
        answers: { ...state.answers, mode: next },
      })
      setMode(next)
      setHasFailed(false)
    } catch {
      setHasFailed(true)
    }
  }
  return (
    <SettingRow
      name={p("standard.name")}
      explanation={`${p("standard.text")} ${a(`mode.${mode}Text`)}`}
      defaultValue={a(`mode.${STANDARD}`)}
      isDefault={mode === STANDARD}
      onReset={() => void save(STANDARD)}
    >
      {(labels) => (
        <>
          <Select
            value={mode}
            onValueChange={(value) => {
              const next = MODES.find((one) => one === value)
              if (next) void save(next)
            }}
          >
            <SelectTrigger {...labels} className="w-56 max-w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {MODES.map((one) => (
                <SelectItem key={one} value={one}>
                  {a(`mode.${one}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <span role="status" className="text-xs/5 text-destructive">
            {hasFailed && p("standard.failed")}
          </span>
          {!isUsed && (
            <span className="text-xs/5 text-warning">
              {p("standard.unused")}
            </span>
          )}
        </>
      )}
    </SettingRow>
  )
}

const ALWAYS = ["controls", "delete", "secret", "risk"] as const

function AlwaysAsks() {
  return (
    <Group title={p("always.title")}>
      <p className="text-muted-foreground">{p("always.text")}</p>
      <ul className="divide-y border">
        {ALWAYS.map((kind) => (
          <li key={kind} className="flex flex-col px-3 py-1.5">
            <span>{p(`always.${kind}`)}</span>
            <span className="text-2xs text-muted-foreground">
              {p(`always.${kind}Text`)}
            </span>
          </li>
        ))}
      </ul>
    </Group>
  )
}

function EnginePermissions({ source }: { source: PermissionsSource }) {
  const now = useNow()
  const [rules, readRules] = useLoaded(
    React.useCallback(() => source.rules(), [source])
  )
  const [answers, readAnswers] = useLoaded(
    React.useCallback(() => source.answers(), [source])
  )
  const [clients, readClients] = useLoaded(
    React.useCallback(async () => source.clients?.() ?? null, [source])
  )
  const [notice, setNotice] = React.useState<{
    text: string
    isProblem: boolean
  } | null>(null)
  const title = React.useRef<HTMLHeadingElement>(null)
  React.useEffect(
    () =>
      source.watch(() => {
        readRules()
        readAnswers()
        readClients()
      }),
    [source, readRules, readAnswers, readClients]
  )

  const revoke = (call: Promise<void>, done: PermissionTextKey) => {
    call.then(
      () => {
        setNotice({ text: p(done), isProblem: false })
        // The pressed button goes away with its rule.
        title.current?.focus()
        readRules()
      },
      (error: unknown) =>
        setNotice({
          text: p("rules.failed", { reason: reasonOf(error) }),
          isProblem: true,
        })
    )
  }

  return (
    <>
      <Group
        title={p("rules.title")}
        titleRef={title}
        action={
          rules.state === "ready" &&
          rules.value.length > 0 && (
            <Button
              variant="destructive"
              size="sm"
              onClick={() => revoke(source.endAllRules(), "rules.revokedAll")}
            >
              {p("rules.revokeAll")}
            </Button>
          )
        }
      >
        <p
          role="status"
          className={
            notice?.isProblem ? "text-destructive" : "text-muted-foreground"
          }
        >
          {notice?.text}
        </p>
        <Part loaded={rules} onRetry={readRules}>
          {(value) => (
            <div className="border">
              <RuleList
                rules={value}
                now={now}
                onRevoke={(rule) =>
                  revoke(source.endRule(rule.id), "rules.revoked")
                }
              />
            </div>
          )}
        </Part>
      </Group>
      <Group title={p("clients.title")}>
        <Part loaded={clients} onRetry={readClients}>
          {(value) =>
            value === null || value.length === 0 ? (
              <p className="text-muted-foreground">
                {p(value === null ? "clients.unavailable" : "clients.none")}
              </p>
            ) : (
              <ul className="divide-y border">
                {value.map(({ id, name, mode, connected }) => (
                  <li
                    key={id}
                    className="flex min-w-0 flex-wrap gap-x-4 px-3 py-1.5"
                  >
                    <span className="min-w-40 flex-1 wrap-anywhere">
                      <UntrustedText text={name.untrusted_content} />
                    </span>
                    <span>{a(`mode.${mode}`)}</span>
                    <span className="text-muted-foreground">
                      {p("clients.since", { time: moment(connected, now) })}
                    </span>
                  </li>
                ))}
              </ul>
            )
          }
        </Part>
      </Group>
      <Group title={p("answers.title")}>
        <Part loaded={answers} onRetry={readAnswers}>
          {(value) =>
            value.length === 0 ? (
              <p className="text-muted-foreground">{p("answers.none")}</p>
            ) : (
              <ul className="divide-y border">
                {value.map(({ id, time, requester, sentence, answer }) => (
                  <li key={id} className="px-3 py-1.5 wrap-anywhere">
                    <span className="font-medium">
                      {a(`decision.${answer}`)}
                    </span>{" "}
                    <time
                      dateTime={new Date(time).toISOString()}
                      title={fullTime(time)}
                    >
                      {moment(time, now)}
                    </time>
                    <span className="text-muted-foreground">
                      {": "}
                      <UntrustedText
                        limit={Infinity}
                        text={p("answers.for", {
                          sentence: `${sentence}.`,
                          requester: requester.untrusted_content,
                        })}
                      />
                    </span>
                  </li>
                ))}
              </ul>
            )
          }
        </Part>
      </Group>
    </>
  )
}

function Group({
  title,
  titleRef,
  action,
  children,
}: {
  title: string
  titleRef?: React.Ref<HTMLHeadingElement>
  action?: React.ReactNode
  children: React.ReactNode
}) {
  const id = React.useId()
  return (
    <section
      aria-labelledby={id}
      className="flex flex-col gap-2 border-b py-4 text-xs/5 last:border-b-0"
    >
      <div className="flex min-h-7 flex-wrap items-center justify-between gap-2">
        <h3
          id={id}
          ref={titleRef}
          tabIndex={titleRef ? -1 : undefined}
          className="text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {title}
        </h3>
        {action}
      </div>
      {children}
    </section>
  )
}

function Part<Value>({
  loaded,
  onRetry,
  children,
}: {
  loaded: Loaded<Value>
  onRetry: () => void
  children: (value: Value) => React.ReactNode
}) {
  if (loaded.state === "loading") {
    return <p className="text-muted-foreground">{p("loading")}</p>
  }
  if (loaded.state === "ready") return children(loaded.value)
  return (
    <div role="alert" className="flex flex-col items-start gap-2">
      <p className="wrap-anywhere text-destructive">
        {p("loadFailed", { reason: loaded.reason })}
      </p>
      <Button variant="outline" size="sm" onClick={onRetry}>
        {p("tryAgain")}
      </Button>
    </div>
  )
}
