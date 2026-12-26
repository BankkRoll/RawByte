import * as React from "react"

import { ProjectsProvider, useProjects } from "@/projects/projects-context"
import type { ProjectId } from "@/projects/source"

import type { MemoryProjects } from "./memory-projects"

/** What the screens show of one project. */
type Data<Sources> = {
  /** The project that is open at the start. */
  first: Sources
  /** Every other project. */
  other: Sources
  /** While none is open. */
  none: Sources
}

/** Gives the lab the data of the project that is open. */
export function LabProjects<Sources>({
  projects,
  children,
  ...data
}: Data<Sources> & {
  projects: MemoryProjects
  children: (sources: Sources) => React.ReactNode
}) {
  return (
    <ProjectsProvider source={projects}>
      <Chosen {...data} firstId={projects.firstId}>
        {children}
      </Chosen>
    </ProjectsProvider>
  )
}

function Chosen<Sources>({
  first,
  other,
  none,
  firstId,
  children,
}: Data<Sources> & {
  firstId: ProjectId | null
  children: (sources: Sources) => React.ReactNode
}) {
  const state = useProjects()?.state
  const open = state?.open?.id
  if (open === undefined) return children(none)
  return children(open === firstId ? first : other)
}
