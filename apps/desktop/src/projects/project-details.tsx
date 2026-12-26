import * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

import { ApprovalView } from "@/approval/approval-view"
import type { OpenApproval } from "@/approval/source"
import { j } from "@/messages/projects"
import { formatCount, formatMoment } from "@/traffic/formats"

import { focusWorkspace } from "./project-actions"
import type { ProjectRow, ProjectView } from "./project-home"
import { type NamedProject, ProjectError, type ProjectSummary } from "./source"
import { problemOf, type ProjectsState, type ProjectsStore } from "./store"

const RECORD = {
  checking: "details.recordChecking",
  intact: "details.recordIntact",
  altered: "details.recordAltered",
  unreadable: "details.recordUnreadable",
} as const

/** What is known about the selected project, and what can be done with it. */
export function ProjectDetails({
  row,
  view,
  store,
  state,
  onOpen,
  onNaming,
}: {
  row: ProjectRow
  view: ProjectView
  store: ProjectsStore
  state: ProjectsState
  onOpen: (project: NamedProject) => void
  onNaming: (purpose: "rename" | "duplicate", project: NamedProject) => void
}) {
  if (row.kind === "unusable") {
    const { folder, reason, next } = row.folder
    return (
      <Frame title={folder}>
        <Warning text={[reason, next].filter(Boolean).join(" ")} />
        <Facts facts={[[j("details.folder"), folder]]} />
      </Frame>
    )
  }

  const { project } = row
  const isOpen = state.open?.id === project.id
  const isGone = project.created === undefined
  const isOff = state.phase !== "ready" || state.work !== null
  const move = async (change: Parameters<ProjectsStore["move"]>[0]) => {
    await store.move(change, project)
    focusWorkspace()
  }
  const button = (
    label: Parameters<typeof j>[0],
    onClick: () => void,
    variant: "outline" | "default" | "destructive" = "outline"
  ) => (
    <Button variant={variant} disabled={isOff} onClick={onClick}>
      {j(label)}
    </Button>
  )

  return (
    <Frame title={project.name}>
      {isGone && <Warning text={j("details.gone")} />}
      <Facts
        facts={[
          ...(project.created === undefined
            ? []
            : [[j("details.created"), formatMoment(project.created)] as const]),
          ...(!project.archived
            ? []
            : [
                [
                  j("details.archived"),
                  formatMoment(project.archived),
                ] as const,
              ]),
        ]}
      />
      {isOpen && !isGone && state.phase === "ready" && (
        <Summary store={store} project={project} />
      )}
      <div className="flex flex-wrap gap-2">
        {view === "present" && (
          <>
            {isOpen
              ? button("do.close", () => {
                  void store.close(project).then(focusWorkspace)
                })
              : button("do.open", () => onOpen(project), "default")}
            {!isGone && (
              <>
                {button("do.rename", () => onNaming("rename", project))}
                {button("do.duplicate", () => onNaming("duplicate", project))}
                {button("do.archive", () => void move("archive"))}
                {button("do.remove", () => void move("remove"), "destructive")}
              </>
            )}
          </>
        )}
        {view === "archived" && (
          <>
            {button("do.unarchive", () => void move("unarchive"), "default")}
            {button("do.remove", () => void move("remove"), "destructive")}
          </>
        )}
        {view === "deleted" &&
          button("do.restore", () => void move("restore"), "default")}
      </div>
      {isOpen && !isGone && (
        <p className="text-muted-foreground">{j("details.closes")}</p>
      )}
      {view === "deleted" && (
        <Erase store={store} project={project} isOff={isOff} />
      )}
    </Frame>
  )
}

function Frame({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  return (
    <div className="flex size-full flex-col gap-3 overflow-y-auto p-(--pane-padding) text-xs/5">
      <h3 className="shrink-0 text-sm font-medium wrap-anywhere">
        <UntrustedText text={title} />
      </h3>
      {children}
    </div>
  )
}

function Warning({ text }: { text: string }) {
  return (
    <div className="flex shrink-0 items-start gap-2 border border-warning p-3">
      <WarningIcon
        aria-hidden="true"
        className="mt-0.75 size-3.5 shrink-0 text-warning"
      />
      <p className="min-w-0 wrap-anywhere">
        <UntrustedText text={text} />
      </p>
    </div>
  )
}

function Facts({ facts }: { facts: readonly (readonly [string, string])[] }) {
  if (facts.length === 0) return null
  return (
    <dl className="grid shrink-0 grid-cols-[minmax(6rem,auto)_minmax(0,1fr)] gap-x-4 gap-y-1">
      {facts.map(([name, value]) => (
        <React.Fragment key={name}>
          <dt className="text-muted-foreground">{name}</dt>
          <dd className="wrap-anywhere">
            <UntrustedText text={value} />
          </dd>
        </React.Fragment>
      ))}
    </dl>
  )
}

function Summary({
  store,
  project: { id },
}: {
  store: ProjectsStore
  project: NamedProject
}) {
  const [summary, setSummary] = React.useState<ProjectSummary | null>(null)
  const [problem, setProblem] = React.useState<string | null>(null)
  const { lists } = store.get()
  React.useEffect(() => {
    let isCurrent = true
    store.source.summary(id).then(
      (next) => {
        if (!isCurrent) return
        setSummary(next)
        setProblem(null)
      },
      (error: unknown) => {
        if (isCurrent) setProblem(problemOf(error).reason)
      }
    )
    return () => {
      isCurrent = false
    }
    // Each reading of the lists is a reason to look again.
  }, [store, id, lists])

  if (problem !== null) {
    return (
      <p role="alert" className="text-destructive">
        <UntrustedText text={j("details.failed", { reason: problem })} />
      </p>
    )
  }
  if (!summary) return null
  return (
    <Facts
      facts={[
        [j("details.requests"), formatCount(summary.exchanges)],
        [
          j("details.traffic"),
          j(
            summary.isStopped
              ? "details.trafficStopped"
              : "details.trafficAllowed"
          ),
        ],
        [j("details.record"), j(RECORD[summary.record])],
      ]}
    />
  )
}

/** Deleting for good needs the typed name, and then a yes to the engine's own question. */
function Erase({
  store,
  project,
  isOff,
}: {
  store: ProjectsStore
  project: NamedProject
  isOff: boolean
}) {
  const id = React.useId()
  const [typed, setTyped] = React.useState("")
  const [asked, setAsked] = React.useState<OpenApproval["id"] | null>(null)
  const [outcome, setOutcome] = React.useState<string | null>(null)
  const status = React.useRef<HTMLParagraphElement>(null)

  const erase = async () => {
    setOutcome(null)
    try {
      await store.erase({ id: project.id, name: typed }, setAsked)
      focusWorkspace()
    } catch (error) {
      const { reason, next } = problemOf(error)
      setOutcome(
        error instanceof ProjectError && error.isDenied
          ? j("erase.denied")
          : j("erase.failed", {
              reason: [reason, next].filter(Boolean).join(" "),
            })
      )
      setAsked(null)
      // The buttons of the question are gone, and the focus must not go with them.
      requestAnimationFrame(() => {
        if (document.activeElement === document.body) status.current?.focus()
      })
    }
  }

  return (
    <section
      aria-labelledby={id}
      className="flex shrink-0 flex-col gap-2 border-t pt-3"
    >
      <h4 id={id} className="font-medium">
        {j("erase.title")}
      </h4>
      <p className="text-muted-foreground">{j("erase.text")}</p>
      <p
        ref={status}
        role="status"
        tabIndex={-1}
        className="wrap-anywhere outline-none empty:sr-only"
      >
        {outcome !== null && <UntrustedText text={outcome} />}
      </p>
      {asked === null ? (
        <form
          className="flex flex-col items-start gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            if (!isOff && typed !== "") void erase()
          }}
        >
          <Label htmlFor={`${id}-name`}>{j("erase.name")}</Label>
          <Input
            id={`${id}-name`}
            value={typed}
            autoComplete="off"
            spellCheck={false}
            className="max-w-96"
            onChange={(event) => setTyped(event.target.value)}
          />
          <Button
            type="submit"
            variant="destructive"
            disabled={isOff || typed === ""}
          >
            {j("erase.button")}
          </Button>
        </form>
      ) : (
        <ApprovalView
          key={asked}
          approval={{
            id: asked,
            sentence: j("erase.title"),
            choices: ["once"],
          }}
          source={store.source.approvals}
          hasFocus
        />
      )}
    </section>
  )
}
