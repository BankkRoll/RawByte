import * as React from "react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import { Switch } from "@rawbyte/ui/components/switch"
import { Textarea } from "@rawbyte/ui/components/textarea"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { CommandButton } from "@/actions/command-button"
import { ApprovalView } from "@/approval/approval-view"
import { ApprovalError } from "@/approval/source"
import { t } from "@/messages"
import { c } from "@/messages/capture"
import { ErrorState, LoadingState } from "@/states/screen-states"
import { copyText } from "@/traffic/clipboard"
import { formatMoment, formatTime } from "@/traffic/formats"
import { useLoaded } from "@/traffic/use-loaded"

import { startProxy, whyNotStart } from "./capture-bar"
import { reportFailure, useCaptureView } from "./capture-context"
import type { ProxyOutput } from "./source"
import type { CaptureStore, CaptureView } from "./store"
import { useQuestion } from "./use-question"

/** Starts and stops the proxy, and holds what a browser needs to use it. */
export function ProxySettings({ store }: { store: CaptureStore }) {
  const view = useCaptureView(store)
  if (view.phase === "loading") {
    return (
      <div className="h-48">
        <LoadingState name={c("loading")} />
      </div>
    )
  }
  if (view.phase === "failed") {
    return (
      <ErrorState
        title={c("readFailed")}
        reason={view.error ?? ""}
        code="capture.status"
        isDataSafe
        onRetry={() => void store.refresh()}
      />
    )
  }
  return (
    <>
      <Listener store={store} view={view} />
      {view.proxy && <Troubles troubles={view.proxy.troubles} />}
      <Authority
        // The first start creates the certificate.
        key={view.proxy?.run ?? "none"}
        store={store}
      />
      <PassThrough store={store} view={view} />
    </>
  )
}

function Section({
  title,
  text,
  children,
}: {
  title: string
  text?: string
  children: React.ReactNode
}) {
  const id = React.useId()
  return (
    <section
      aria-labelledby={id}
      className="flex flex-col gap-3 border-b py-4 text-xs/5 last:border-b-0"
    >
      <h3 id={id} className="text-sm font-medium">
        {title}
      </h3>
      {text && <p className="text-muted-foreground">{text}</p>}
      {children}
    </section>
  )
}

function Listener({ store, view }: { store: CaptureStore; view: CaptureView }) {
  const id = React.useId()
  const { proxy, settings } = view
  const [port, setPort] = React.useState("")
  const [isWrong, setIsWrong] = React.useState(false)
  const start = () => {
    const text = port.trim()
    const number = Number(text)
    const isValid =
      text === "" || (/^\d{1,5}$/.test(text) && number > 0 && number < 65_536)
    setIsWrong(!isValid)
    if (isValid && whyNotStart(view) === undefined) {
      void startProxy(store, text === "" ? null : number)
    }
  }
  return (
    <Section title={c("settings.title")} text={c("settings.text")}>
      <p role="status">
        {proxy ? (
          <>
            {c("settings.on")}{" "}
            <span className="font-medium" data-testid="proxy-address">
              {proxy.address}
            </span>
          </>
        ) : (
          c(view.work === "starting" ? "off.starting" : "settings.off")
        )}
      </p>
      {proxy ? (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            onClick={() => void copyText(proxy.address)}
          >
            {c("settings.copyAddress")}
          </Button>
          <CommandButton action="proxy.stop" variant="outline" />
        </div>
      ) : (
        <form
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            start()
          }}
        >
          <Label htmlFor={`${id}-port`} className="text-xs">
            {c("settings.port")}
          </Label>
          <div className="flex flex-wrap items-center gap-2">
            <Input
              id={`${id}-port`}
              inputMode="numeric"
              autoComplete="off"
              className="w-28"
              value={port}
              placeholder={settings?.port ? String(settings.port) : ""}
              aria-invalid={isWrong || undefined}
              aria-describedby={`${id}-text`}
              onChange={(event) => {
                setPort(event.target.value)
                setIsWrong(false)
              }}
            />
            {/* The form starts it, so that the port counts and Enter works too. */}
            <ActionButton
              label={t("action.proxy.start")}
              unavailable={whyNotStart(view)}
              variant="outline"
              type="submit"
            >
              {t("action.proxy.start")}
            </ActionButton>
          </div>
          <p id={`${id}-text`} className="text-muted-foreground">
            {c("settings.portText")}
          </p>
          <p role="alert" className="text-destructive empty:hidden">
            {isWrong && c("settings.portWrong")}
          </p>
        </form>
      )}
    </Section>
  )
}

function Troubles({ troubles }: { troubles: ProxyOutput["troubles"] }) {
  return (
    <Section title={c("troubles.title")}>
      {troubles.length === 0 ? (
        <p className="text-muted-foreground">{c("troubles.none")}</p>
      ) : (
        <ul
          tabIndex={0}
          aria-label={c("troubles.label")}
          className="max-h-64 overflow-y-auto border outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {troubles.map(({ time, problem, next, traffic }, index) => {
            const { host, evidence } = traffic.untrusted_content
            return (
              <li
                key={index}
                className="border-b px-3 py-2 wrap-anywhere last:border-b-0"
              >
                <p className="flex gap-2">
                  <span className="shrink-0 text-muted-foreground tabular-nums">
                    {formatTime(time)}
                  </span>
                  {host !== null && <UntrustedText text={host} limit={300} />}
                </p>
                <p>{problem}</p>
                <p className="text-muted-foreground">{next}</p>
                {evidence !== "" && (
                  <p className="text-muted-foreground">
                    <UntrustedText text={evidence} limit={500} />
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      )}
    </Section>
  )
}

function Authority({ store }: { store: CaptureStore }) {
  const { asked, approvals, ask } = useQuestion(store.source.approvals)
  const { value, error, retry, isLoading } = useLoaded("authority", () =>
    store.source.authority()
  )
  const [phase, setPhase] = React.useState<
    "idle" | "working" | "replaced" | "denied"
  >("idle")
  const status = React.useRef<HTMLParagraphElement>(null)
  const replace = async () => {
    setPhase("working")
    try {
      await ask((onAsked) => store.source.replaceAuthority(onAsked))
      setPhase("replaced")
      retry()
    } catch (failure) {
      const isDenied =
        failure instanceof ApprovalError && failure.kind === "denied"
      setPhase(isDenied ? "denied" : "idle")
      if (!isDenied) reportFailure("failed.authority", failure)
    } finally {
      // The buttons of the question are gone, and the focus must not go with them.
      status.current?.focus()
      void store.refresh()
    }
  }
  return (
    <Section title={c("authority.title")} text={c("authority.text")}>
      <p
        ref={status}
        role="status"
        tabIndex={-1}
        className="outline-none empty:hidden"
      >
        {phase === "working" && asked === null && c("authority.replacing")}
        {phase === "replaced" && c("authority.replaced")}
        {phase === "denied" && c("authority.denied")}
      </p>
      {error !== null ? (
        <div role="alert" className="flex flex-col items-start gap-2">
          <p className="wrap-anywhere text-destructive">
            {c("authority.failed")}. {error}
          </p>
          <Button variant="outline" onClick={retry}>
            {c("tryAgain")}
          </Button>
        </div>
      ) : isLoading ? null : !value ? (
        <p className="text-muted-foreground">{c("authority.none")}</p>
      ) : (
        <>
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] border">
            {(
              [
                ["authority.name", value.name],
                ["authority.fingerprint", value.fingerprint],
                ["authority.until", formatMoment(value.valid_until)],
              ] as const
            ).map(([name, text]) => (
              <React.Fragment key={name}>
                <dt className="border-b px-3 py-1 text-muted-foreground nth-last-2:border-b-0">
                  {c(name)}
                </dt>
                <dd className="border-b px-3 py-1 break-all last:border-b-0">
                  {text}
                </dd>
              </React.Fragment>
            ))}
          </dl>
          <p className="text-muted-foreground">{c("authority.copyText")}</p>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              onClick={() => void copyText(value.certificate)}
            >
              {c("authority.copy")}
            </Button>
            <Button
              variant="outline"
              onClick={() => void copyText(value.fingerprint)}
            >
              {c("authority.copyFingerprint")}
            </Button>
            <Button
              variant="outline"
              aria-disabled={phase === "working" || undefined}
              onClick={() => {
                if (phase !== "working") void replace()
              }}
            >
              {c("authority.replace")}
            </Button>
          </div>
        </>
      )}
      {asked !== null && (
        <ApprovalView
          key={asked}
          approval={{
            id: asked,
            sentence: c("authority.question"),
            choices: ["once"],
          }}
          source={approvals}
          hasFocus
        />
      )}
    </Section>
  )
}

function PassThrough({
  store,
  view,
}: {
  store: CaptureStore
  view: CaptureView
}) {
  const id = React.useId()
  const { settings } = view
  const stored = settings?.pass_through.join("\n") ?? ""
  const [text, setText] = React.useState<string | null>(null)
  const [problem, setProblem] = React.useState<string | null>(null)
  const [isSaved, setIsSaved] = React.useState(false)
  const recordsOutside = settings?.records_outside ?? false
  const save = async () => {
    const hosts = (text ?? stored)
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line !== "")
    setProblem(null)
    setIsSaved(false)
    try {
      await store.set({ pass_through: hosts, records_outside: recordsOutside })
      setText(null)
      setIsSaved(true)
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error))
    }
  }
  return (
    <>
      <Section title={c("pass.title")} text={c("pass.text")}>
        {settings === null && (
          <p role="alert" className="text-warning">
            {c("settings.unreadable")}
          </p>
        )}
        <Textarea
          aria-label={c("pass.label")}
          spellCheck={false}
          autoComplete="off"
          className="max-h-64 min-h-20"
          value={text ?? stored}
          aria-invalid={problem !== null || undefined}
          aria-describedby={`${id}-problem`}
          onChange={(event) => {
            setText(event.target.value)
            setIsSaved(false)
          }}
        />
        <div className="flex flex-wrap items-center gap-3">
          <Button variant="outline" onClick={() => void save()}>
            {c("pass.save")}
          </Button>
          <span role="status">{isSaved && c("pass.saved")}</span>
        </div>
        <p
          id={`${id}-problem`}
          role="alert"
          className="wrap-anywhere text-destructive empty:hidden"
        >
          {problem !== null && <UntrustedText text={problem} limit={500} />}
        </p>
      </Section>
      <Section title={c("outside.title")} text={c("outside.text")}>
        <Switch
          aria-label={c("outside.title")}
          checked={recordsOutside}
          disabled={settings === null}
          onCheckedChange={(isOn) =>
            void store
              .set({
                pass_through: settings?.pass_through ?? [],
                records_outside: isOn,
              })
              .catch((error: unknown) => reportFailure("failed.set", error))
          }
        />
      </Section>
    </>
  )
}
