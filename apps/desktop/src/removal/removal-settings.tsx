import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import { Checkbox } from "@rawbyte/ui/components/checkbox"

import type { Platform } from "@/actions/chords"
import { ApprovalView } from "@/approval/approval-view"
import {
  ApprovalError,
  type ApprovalSource,
  type OpenApproval,
} from "@/approval/source"
import { r, removalName } from "@/messages/removal"
import { PLATFORM } from "@/platform/platform"

import { RemovalContext } from "./removal-context"
import {
  type Leftovers,
  presentKinds,
  type RemovalKind,
  type RemovalSource,
} from "./source"

type System = Exclude<Platform, "windows">

/** Lets a person delete what Rawbyte keeps, where no uninstaller does it. */
export function RemovalSettings() {
  const source = React.use(RemovalContext)
  const id = React.useId()
  return (
    <section
      aria-labelledby={id}
      className="flex flex-col gap-3 border-b py-4 text-xs/5"
    >
      <h3 id={id} className="text-sm font-medium">
        {r("title")}
      </h3>
      {PLATFORM === "windows" ? (
        <p className="text-muted-foreground">{r("windows")}</p>
      ) : source ? (
        <Removal source={source} system={PLATFORM} />
      ) : (
        <p className="text-muted-foreground">{r("unavailable")}</p>
      )}
    </section>
  )
}

type Phase = "looking" | "ready" | "asking" | "removing" | "findFailed"
type Outcome = { kinds: readonly RemovalKind[]; hasFailed: boolean }

function Removal({
  source,
  system,
}: {
  source: RemovalSource
  system: System
}) {
  const [phase, setPhase] = React.useState<Phase>("looking")
  const [found, setFound] = React.useState<Leftovers | null>(null)
  const [ticked, setTicked] = React.useState<readonly RemovalKind[]>([])
  const [isMissing, setIsMissing] = React.useState(false)
  const [asked, setAsked] = React.useState<OpenApproval["id"] | null>(null)
  const [isDenied, setIsDenied] = React.useState(false)
  const status = React.useRef<HTMLDivElement>(null)
  const [outcome, setOutcome] = React.useState<Outcome | null>(null)

  const [looks, setLooks] = React.useState(1)

  React.useEffect(() => {
    let isCurrent = true
    source.find().then(
      (next) => {
        if (!isCurrent) return
        setFound(next)
        setPhase("ready")
      },
      () => {
        if (isCurrent) setPhase("findFailed")
      }
    )
    return () => {
      isCurrent = false
    }
  }, [source, looks])
  const lookAgain = () => setLooks((count) => count + 1)

  const remove = async (kinds: readonly RemovalKind[]) => {
    setPhase("asking")
    setOutcome(null)
    setIsDenied(false)
    try {
      setFound(await source.remove(kinds, setAsked))
      setTicked([])
      setOutcome({ kinds, hasFailed: false })
      setPhase("ready")
    } catch (error) {
      if (error instanceof ApprovalError && error.kind === "denied") {
        setIsDenied(true)
        setPhase("ready")
      } else {
        setTicked([])
        setOutcome({ kinds, hasFailed: true })
        lookAgain()
      }
    } finally {
      setAsked(null)
      // The buttons of the question are gone, and the focus must not go with them.
      status.current?.focus()
    }
  }
  // The question belongs to this place only until it is answered.
  const approvals = React.useMemo<ApprovalSource>(
    () => ({
      question: (id, choice) => source.approvals.question(id, choice),
      answer: async (id, answer) => {
        await source.approvals.answer(id, answer)
        setAsked(null)
        // The removal may already be over.
        if (answer.choice !== "deny") {
          setPhase((old) => (old === "asking" ? "removing" : old))
        }
      },
    }),
    [source]
  )

  const present = found ? presentKinds(found) : []
  const nameOf = (kind: RemovalKind) =>
    removalName(kind, system, {
      count:
        kind === "secrets" ? (found?.secrets ?? 0) : (found?.projects ?? 0),
      folder: found?.projectsFolder ?? "",
    })

  return (
    <>
      <div ref={status} role="status" tabIndex={-1} className="outline-none">
        {phase === "looking" && <p>{r("looking")}</p>}
        {phase === "removing" && <p>{r("removing")}</p>}
        {phase === "ready" && isDenied && <p>{r("denied")}</p>}
        {phase === "ready" && outcome && (
          <OutcomeText
            outcome={outcome}
            left={present
              .filter((kind) => outcome.kinds.includes(kind))
              .map(nameOf)}
            system={system}
          />
        )}
      </div>
      {phase === "findFailed" && (
        <div role="alert" className="flex flex-col items-start gap-2">
          <p className="text-destructive">{r("findFailed")}</p>
          <Button
            variant="outline"
            onClick={() => {
              setPhase("looking")
              lookAgain()
            }}
          >
            {r("tryAgain")}
          </Button>
        </div>
      )}
      {phase === "ready" && present.length === 0 && !outcome && (
        <p className="text-muted-foreground">{r("empty")}</p>
      )}
      {phase === "ready" && present.length > 0 && (
        <>
          <p className="text-muted-foreground">{r("text")}</p>
          <div className="flex flex-col border">
            {present.map((kind) => (
              <Choice
                key={kind}
                name={nameOf(kind)}
                text={r(`${kind}Text`)}
                isTicked={ticked.includes(kind)}
                onChange={(isTicked) => {
                  setIsMissing(false)
                  setTicked((old) =>
                    isTicked
                      ? [...old, kind]
                      : old.filter((other) => other !== kind)
                  )
                }}
              />
            ))}
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <Button
              variant="destructive"
              onClick={() => {
                if (ticked.length === 0) setIsMissing(true)
                else void remove(ticked)
              }}
            >
              {r("remove")}
            </Button>
            <span role="alert" className="text-destructive">
              {isMissing && r("nothingTicked")}
            </span>
          </div>
        </>
      )}
      {asked !== null && (
        <ApprovalView
          key={asked}
          approval={{ id: asked, sentence: r("title"), choices: ["once"] }}
          source={approvals}
          hasFocus
        />
      )}
    </>
  )
}

function Choice({
  name,
  text,
  isTicked,
  onChange,
}: {
  name: string
  text: string
  isTicked: boolean
  onChange: (isTicked: boolean) => void
}) {
  const id = React.useId()
  return (
    <div className="flex items-start gap-3 border-b p-3 last:border-b-0">
      <Checkbox
        id={id}
        className="mt-0.5"
        checked={isTicked}
        aria-describedby={`${id}-text`}
        onCheckedChange={(checked) => onChange(checked === true)}
      />
      <div className="min-w-0">
        <label htmlFor={id} className="font-medium wrap-anywhere">
          {name}
        </label>
        <p id={`${id}-text`} className="text-muted-foreground">
          {text}
        </p>
      </div>
    </div>
  )
}

function OutcomeText({
  outcome,
  left,
  system,
}: {
  outcome: Outcome
  left: readonly string[]
  system: System
}) {
  return (
    <div className="flex flex-col gap-2 border p-3">
      {outcome.hasFailed ? (
        <p className="text-destructive">{r("failed")}</p>
      ) : left.length > 0 ? (
        <>
          <p className="text-destructive">{r("done.partly")}</p>
          <ul className="wrap-anywhere">
            {left.map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
        </>
      ) : (
        <p>{r("done.all")}</p>
      )}
      {!outcome.hasFailed && outcome.kinds.includes("settings") && (
        <p>{r("done.settings")}</p>
      )}
      {!outcome.hasFailed && <p>{r(`done.${system}`)}</p>}
    </div>
  )
}
