import * as React from "react"

import { useActions, useScreenActions } from "@/actions/action-context"
import { useAgent } from "@/agent/agent-context"
import { t } from "@/messages"
import { j } from "@/messages/projects"

import { useProjects } from "./projects-context"
import { ProjectNotice } from "./project-notice"
import type { ProjectQuestions } from "./questions"

const NameDialog = React.lazy(async () => ({
  default: (await import("./name-dialog")).NameDialog,
}))
const WaitingQuestions = React.lazy(async () => ({
  default: (await import("./waiting-questions")).WaitingQuestions,
}))

/** The control that had the focus may be gone with the old project. */
export function focusWorkspace(): void {
  requestAnimationFrame(() => {
    if (document.activeElement === document.body) {
      document.getElementById("workspace")?.focus()
    }
  })
}

/**
 * Carries out the project actions of menus, shortcuts and search on every screen, and shows below
 * the top bar what concerns the open project as a whole.
 *
 * @param props.questions The questions of the open project, or null without one.
 */
export function ProjectActions({
  questions,
}: {
  questions: ProjectQuestions | null
}) {
  const projects = useProjects()
  const { run } = useActions()
  // The agent lists everything that waits, so it must not stand here a second time.
  const hasAgent = useAgent() !== null
  const [isNaming, setIsNaming] = React.useState(false)
  const state = projects?.state
  const isOff =
    state?.phase !== "ready"
      ? t("unavailable.engine")
      : state.work
        ? j("off.busy")
        : undefined
  const open = state?.open ?? null

  useScreenActions(
    projects === null
      ? {}
      : {
          "project.new": { run: () => setIsNaming(true), reason: isOff },
          "project.open": {
            run: () => {
              projects.setWantsSearch(true)
              run("go.project")
            },
            reason: isOff,
          },
          "project.close": {
            run: () => {
              if (open) void projects.store.close(open).then(focusWorkspace)
            },
            reason: isOff ?? (open ? undefined : j("off.noneOpen")),
          },
          "project.import": { run: () => undefined, reason: j("off.import") },
          "project.backUp": { run: () => undefined, reason: j("off.backUp") },
        }
  )

  if (!projects) return null
  const { store } = projects
  return (
    <>
      <ProjectNotice
        notice={projects.state.notice}
        onDismiss={() => {
          store.clearNotice()
          focusWorkspace()
        }}
      />
      <React.Suspense>
        {questions && !hasAgent && <WaitingQuestions source={questions} />}
        {isNaming && (
          <NameDialog
            purpose="new"
            closes={open?.name ?? null}
            onSubmit={async (name) => {
              if (await store.create(name)) run("go.traffic")
              else run("go.project")
              focusWorkspace()
            }}
            onClose={() => setIsNaming(false)}
          />
        )}
      </React.Suspense>
    </>
  )
}
