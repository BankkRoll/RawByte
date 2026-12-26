import * as React from "react"
import { MagnifyingGlassIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@rawbyte/ui/components/input-group"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { cn } from "cn"

import { useActions } from "@/actions/action-context"
import { CommandButton } from "@/actions/command-button"
import type { LayoutSpec, PaneId } from "@/areas/layouts"
import { PaneTree } from "@/areas/pane-tree"
import { j } from "@/messages/projects"
import { EmptyState, LoadingState } from "@/states/screen-states"
import { formatMoment } from "@/traffic/formats"

import { NameDialog } from "./name-dialog"
import { focusWorkspace } from "./project-actions"
import { ProjectDetails } from "./project-details"
import { useProjects } from "./projects-context"
import type {
  ListedProject,
  NamedProject,
  ProjectLists,
  UnusableProject,
} from "./source"
import type { ProjectsState, ProjectsStore } from "./store"

const VIEWS = ["present", "archived", "deleted"] as const

/** Which projects are listed. */
export type ProjectView = (typeof VIEWS)[number]

/** One line of the list. `created` is missing for an open project whose folder is gone. */
export type ProjectRow =
  | {
      kind: "project"
      key: string
      project: NamedProject & Partial<ListedProject>
    }
  | { kind: "unusable"; key: string; folder: UnusableProject }

/** Lists what belongs to a view, with everything that has the text in its name. */
export function rowsOf(
  lists: ProjectLists,
  view: ProjectView,
  text: string
): ProjectRow[] {
  const { open, present, deleted } = lists
  const isGone = open !== null && !present.some(({ id }) => id === open.id)
  const projects: (NamedProject & Partial<ListedProject>)[] =
    view === "deleted"
      ? [...deleted]
      : present.filter(
          ({ archived }) => (archived !== null) === (view === "archived")
        )
  if (isGone && view === "present") projects.unshift(open)
  const wanted = text.trim().toLowerCase()
  const isWanted = (name: string) => name.toLowerCase().includes(wanted)
  return [
    ...projects
      .filter(({ name }) => isWanted(name))
      .map((project) => ({
        kind: "project" as const,
        key: project.id,
        project,
      })),
    ...(view === "present" ? lists.unusable : [])
      .filter(({ folder }) => isWanted(folder))
      .map((folder) => ({
        kind: "unusable" as const,
        key: `folder ${folder.folder}`,
        folder,
      })),
  ]
}

/** The projects on this computer, and everything that can be done with one. */
export function ProjectHome({
  layout,
  name,
}: {
  layout: LayoutSpec
  name: string
}) {
  const projects = useProjects()
  if (!projects) return <PaneTree spec={layout} name={name} />
  return <Home {...projects} layout={layout} name={name} />
}

function Home({
  store,
  state,
  wantsSearch,
  setWantsSearch,
  layout,
  name,
}: NonNullable<ReturnType<typeof useProjects>> & {
  layout: LayoutSpec
  name: string
}) {
  const [view, setView] = React.useState<ProjectView>("present")
  const [text, setText] = React.useState("")
  const [chosen, setChosen] = React.useState<string | null>(null)
  const [shown, setShown] = React.useState<PaneId>("projectList")
  const [naming, setNaming] = React.useState<{
    purpose: "rename" | "duplicate"
    project: NamedProject
  } | null>(null)
  const { run } = useActions()
  const { lists, open } = state
  const onFocused = React.useCallback(
    () => setWantsSearch(false),
    [setWantsSearch]
  )

  React.useEffect(() => {
    // Folders can come and go outside Rawbyte, and nothing tells about it.
    const read = () => void store.read()
    read()
    window.addEventListener("focus", read)
    return () => window.removeEventListener("focus", read)
  }, [store])

  if (!lists) {
    if (state.phase === "loading") {
      return <LoadingState name={j("state.connecting")} />
    }
    const isOffline = state.phase === "offline"
    return (
      <EmptyState
        title={j(isOffline ? "state.offline" : "state.failed")}
        description={[
          state.problem?.reason,
          state.problem?.next,
          isOffline && j("state.offlineText"),
        ]
          .filter(Boolean)
          .join(" ")}
        action={
          !isOffline && (
            <Button variant="outline" onClick={() => void store.read()}>
              {j("state.tryAgain")}
            </Button>
          )
        }
      />
    )
  }

  const rows = rowsOf(lists, view, text)
  const selected =
    rows.find(({ key }) => key === chosen) ??
    rows.find(({ key }) => key === open?.id) ??
    rows[0] ??
    null
  const openProject = async (project: NamedProject) => {
    if (await store.open(project)) run("go.traffic")
    focusWorkspace()
  }

  return (
    <>
      <PaneTree
        spec={layout}
        name={name}
        panes={{
          shown,
          onShownChange: setShown,
          content: {
            projectList: (
              <ProjectList
                store={store}
                state={state}
                view={view}
                onViewChange={(next) => {
                  setView(next)
                  setChosen(null)
                }}
                text={text}
                onTextChange={setText}
                wantsFocus={wantsSearch}
                onFocused={onFocused}
                rows={rows}
                selected={selected?.key ?? null}
                onSelect={(key) => {
                  setChosen(key)
                  setShown("projectSummary")
                }}
                onOpen={(project) => void openProject(project)}
              />
            ),
            projectSummary: selected ? (
              <ProjectDetails
                key={selected.key}
                row={selected}
                view={view}
                store={store}
                state={state}
                onOpen={(project) => void openProject(project)}
                onNaming={(purpose, project) => setNaming({ purpose, project })}
              />
            ) : (
              <EmptyState title={name} description={j("details.none")} />
            ),
          },
        }}
      />
      {naming && (
        <NameDialog
          purpose={naming.purpose}
          start={
            naming.purpose === "rename"
              ? naming.project.name
              : j("duplicate.name", { name: naming.project.name })
          }
          onSubmit={(next) => store[naming.purpose](naming.project, next)}
          onClose={() => setNaming(null)}
        />
      )}
    </>
  )
}

function ProjectList({
  store,
  state,
  view,
  onViewChange,
  text,
  onTextChange,
  wantsFocus,
  onFocused,
  rows,
  selected,
  onSelect,
  onOpen,
}: {
  store: ProjectsStore
  state: ProjectsState
  view: ProjectView
  onViewChange: (view: ProjectView) => void
  text: string
  onTextChange: (text: string) => void
  wantsFocus: boolean
  onFocused: () => void
  rows: readonly ProjectRow[]
  selected: string | null
  onSelect: (key: string) => void
  onOpen: (project: NamedProject) => void
}) {
  const field = React.useRef<HTMLInputElement>(null)
  React.useEffect(() => {
    if (!wantsFocus) return
    // The menu or search that led here gives the focus back to its button right after it is gone.
    let clearFrames = 0
    const take = () => {
      const isCovered = document.querySelector("[role=dialog], [role=menu]")
      clearFrames = isCovered ? 0 : clearFrames + 1
      if (clearFrames < 2) {
        frame = requestAnimationFrame(take)
        return
      }
      field.current?.focus()
      onFocused()
    }
    let frame = requestAnimationFrame(take)
    return () => cancelAnimationFrame(frame)
  }, [wantsFocus, onFocused])
  const { phase, work, open, problem } = state
  const isOff = phase !== "ready" || work !== null

  return (
    <div className="flex size-full min-h-0 flex-col">
      <div className="flex shrink-0 flex-col gap-2 border-b p-(--pane-padding)">
        <ToggleGroup
          type="single"
          variant="outline"
          spacing={0}
          aria-label={j("views.label")}
          value={view}
          onValueChange={(value) => {
            const next = VIEWS.find((one) => one === value)
            if (next) onViewChange(next)
          }}
        >
          {VIEWS.map((one) => (
            <ToggleGroupItem key={one} value={one}>
              {j(`view.${one}`)}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <InputGroup className="h-(--control-height)">
          <InputGroupAddon>
            <MagnifyingGlassIcon />
          </InputGroupAddon>
          <InputGroupInput
            ref={field}
            aria-label={j("search.label")}
            placeholder={j("search.label")}
            autoComplete="off"
            spellCheck={false}
            value={text}
            onChange={(event) => onTextChange(event.target.value)}
          />
        </InputGroup>
      </div>
      <p
        role="status"
        className="shrink-0 border-b px-(--pane-padding) py-1 text-xs/5 wrap-anywhere text-muted-foreground empty:sr-only"
      >
        {work ? (
          <UntrustedText text={j(`work.${work.change}`, { name: work.name })} />
        ) : phase === "failed" || phase === "offline" ? (
          [
            j(phase === "failed" ? "state.failed" : "state.offline") + ".",
            problem?.reason,
            problem?.next,
          ]
            .filter(Boolean)
            .join(" ")
        ) : null}
      </p>
      {phase === "failed" && (
        <div className="shrink-0 border-b p-(--pane-padding)">
          <Button variant="outline" size="sm" onClick={() => void store.read()}>
            {j("state.tryAgain")}
          </Button>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto">
        {rows.length === 0 ? (
          <Nothing view={view} isSearch={text.trim() !== ""} />
        ) : (
          <ul aria-label={j(`view.${view}`)} className="divide-y border-b">
            {rows.map((row) => (
              <Row
                key={row.key}
                row={row}
                isOpen={row.key === open?.id}
                isSelected={row.key === selected}
                onSelect={() => onSelect(row.key)}
                onOpen={view === "present" && !isOff ? onOpen : null}
              />
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}

function Nothing({ view, isSearch }: { view: ProjectView; isSearch: boolean }) {
  if (view === "present" && !isSearch) {
    return (
      <EmptyState
        title={j("empty.present")}
        description={j("empty.presentText")}
        action={<CommandButton action="project.new" variant="outline" />}
      />
    )
  }
  return (
    <p className="p-(--pane-padding) text-xs/5 text-muted-foreground">
      {isSearch
        ? j("search.none")
        : j(view === "archived" ? "empty.archived" : "empty.deleted")}
    </p>
  )
}

function Row({
  row,
  isOpen,
  isSelected,
  onSelect,
  onOpen,
}: {
  row: ProjectRow
  isOpen: boolean
  isSelected: boolean
  onSelect: () => void
  /** Null while nothing can be opened. */
  onOpen: ((project: NamedProject) => void) | null
}) {
  const name = row.kind === "project" ? row.project.name : row.folder.folder
  const created = row.kind === "project" ? row.project.created : undefined
  return (
    <li
      className={cn(
        "flex min-w-0 items-center gap-2 pr-(--pane-padding)",
        isSelected && "bg-muted"
      )}
    >
      <button
        type="button"
        aria-pressed={isSelected}
        onClick={onSelect}
        className="flex min-w-0 flex-1 flex-col px-(--pane-padding) py-2 text-left text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        <span className="w-full truncate font-medium">
          <UntrustedText text={name} hasTitle />
        </span>
        <span
          className={cn(
            "w-full truncate text-muted-foreground",
            row.kind === "unusable" && "text-warning"
          )}
        >
          {row.kind === "unusable"
            ? j("row.unusable")
            : isOpen
              ? j("row.open")
              : created !== undefined && formatMoment(created)}
        </span>
      </button>
      {row.kind === "project" && !isOpen && onOpen && (
        <Button
          variant="outline"
          size="sm"
          aria-label={j("do.named", {
            action: j("do.open"),
            name: inert(name),
          })}
          onClick={() => onOpen(row.project)}
        >
          {j("do.open")}
        </Button>
      )}
    </li>
  )
}
